//! A chief's question replaces one turn. The same postman services the
//! wait, so it cannot call a representative on both boards at once.
use crate::{
    Actor, Result,
    board::{self, CHIEF, Message, Phase, Question, Room, Waiting, awake, now},
    corral::{self, Status},
    denied, grouped, postman,
};
use serde_json::{Value, json};
use std::path::Path;

const WAIT_SECONDS: f64 = 300.;

fn check_turn(r: &Room, who: &Actor) -> Result<()> {
    let chief = r.members.last().unwrap();
    if !who.matches(&chief.agent, &chief.instance)
        || r.phase != Phase::Discussing
        || r.wrap
        || !chief.pending
        || !chief.can_say
    {
        return Err(denied("只有组长会讨论时被叫到的总组长可以提问"));
    }
    Ok(())
}

pub(crate) fn question(
    home: &Path,
    who: &Actor,
    target: Option<&str>,
    text: &str,
) -> Result<Value> {
    let id = who.room().ok_or_else(|| denied("只有总组长可以提问"))?;
    let dir = home.join(id);
    let top = grouped::meeting(&dir).ok_or_else(|| denied("组长会还没开始"))?;
    let before = board::read_state(&top)?;
    check_turn(&before, who)?;
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 300 {
        return Err(denied("问题应为 1 到 300 字"));
    }

    // Check the original instances without holding the shared write lock.
    let mut to = None;
    let group = if let Some(target) = target {
        let name = target
            .strip_prefix(id)
            .and_then(|s| s.strip_prefix('/'))
            .filter(|s| *s != "top" && before.members.iter().any(|m| m.id == *s && !m.is_leader()))
            .ok_or_else(|| denied("只能让本场谈成过的组再谈"))?;
        let path = dir.join(name);
        let r = board::read_state(&path)?;
        if !r.followups.is_empty() {
            return Err(denied("这组已经再谈过，每组整场最多一次"));
        }
        let states = postman::recheck(&r).map_err(|_| denied("无法确认该组原来的实例"))?;
        Some((name, path, states))
    } else {
        if before.questions.len() >= 3 {
            return Err(denied("整场最多往上问三个问题"));
        }
        if let Some((name, instance)) = board::read_state(&dir)?.advisor
            && corral::status(&name, &instance) != Status::Gone
        {
            to = Some(name);
        }
        None
    };

    let _lock = board::write_lock(&dir)?;
    let mut r = board::load(&top)?;
    check_turn(&r, who)?;
    if before.members.last().unwrap().last_turn != r.members.last().unwrap().last_turn {
        return Err(denied("这次发言已经结束"));
    }
    crate::writable(&top, &mut r)?;
    if r.elapsed >= u64::from(r.minutes) * 60 {
        return Err(denied("组长会讨论时间已到"));
    }
    let chief = r.members.last_mut().unwrap();
    chief.pending = false;
    chief.can_say = false;
    chief.state = "waiting".into();
    chief.last_turn = awake();
    r.waiting = Some(Waiting {
        started_tick: awake(),
        group: group.as_ref().map(|(name, ..)| name.to_string()),
        sent: false,
    });
    if let Some((_, path, states)) = group {
        let mut g = board::load(&path)?;
        let previous = board::read_state(&path)?;
        postman::begin_followup(&mut g, &states, text)?;
        crate::post(&path, &mut g, CHIEF.into(), "leader", text)?;
        let result = crate::post(&top, &mut r, CHIEF.into(), "leader", text);
        if result.is_err() {
            board::save(&path, &previous)?;
        }
        return result;
    }
    let at = now();
    r.questions.push(Question {
        n: r.questions.len() + 1,
        text: text.into(),
        to,
        state: "waiting".into(),
        asked_at: at,
        expires_at: at + WAIT_SECONDS,
        answer: None,
        answered_by: None,
        answered_at: None,
    });
    crate::post(&top, &mut r, CHIEF.into(), "leader", text)
}

pub(crate) fn answer(dir: &Path, who: &Actor, n: usize, text: &str) -> Result<Value> {
    if !board::is_overview(dir) {
        return Err(denied("请指定有组长会的整场"));
    }
    let _lock = board::write_lock(dir)?;
    let root = board::read_state(dir)?;
    let top = grouped::meeting(dir).ok_or_else(|| denied("组长会还没开始"))?;
    let mut r = board::load(&top)?;
    crate::writable(&top, &mut r)?;
    let start = r.current().started_at;
    let q = r
        .questions
        .get_mut(n - 1)
        .ok_or_else(|| denied("没有这个问题"))?;
    let role = if who.instance.is_none() {
        "user"
    } else if q.to.as_ref() == Some(&who.name)
        && root
            .advisor
            .is_some_and(|(name, instance)| who.matches(&name, &instance))
    {
        "advisor"
    } else {
        return Err(denied("只有用户和收到提问的原主控可以回答"));
    };
    if q.answer.is_some() {
        return Err(denied("这个问题已经答过"));
    }
    if r.phase == Phase::Revising || q.asked_at < start {
        return Err(denied("总组长已开始改定，不能再答"));
    }
    let waiting = q.state == "waiting";
    q.state = "answered".into();
    q.answer = Some(text.into());
    q.answered_by = Some(who.name.clone());
    let at = now();
    q.answered_at = Some(at);
    if waiting {
        r.resume();
    }
    let reply = Message {
        n: r.messages.len() + 1,
        from: who.name.clone(),
        role: role.into(),
        at,
        text: text.into(),
    };
    let mut result = board::append(&top, &mut r, reply)?;
    result["id"] = json!(root.id);
    Ok(result)
}

pub(crate) fn report_group(top: &Path, r: &mut Room, group: &str, g: &Room) -> Result<()> {
    let msg = Message {
        n: r.messages.len() + 1,
        from: group.into(),
        role: "conclusion".into(),
        at: now(),
        text: g
            .current()
            .conclusion
            .clone()
            .unwrap_or_else(|| format!("{group} 没谈成，结论仍是上一份")),
    };
    r.resume();
    board::write_message(top, r, msg)
}

pub(crate) fn wait(top: &Path, snapshot: &Room, wait: &Waiting) -> Result<()> {
    let dir = top.parent().unwrap();
    let chief = snapshot.members.last().unwrap();
    let status = corral::status(&chief.agent, &chief.instance);
    let mut advisor = None;
    if wait.group.is_none()
        && snapshot.questions.last().unwrap().to.is_some()
        && awake() - wait.started_tick < WAIT_SECONDS
        && let Some((name, instance)) = board::read_state(dir)?.advisor
    {
        advisor = Some((name.clone(), corral::status(&name, &instance)));
    }

    let lock = board::write_lock(dir)?;
    let mut r = board::load(top)?;
    if r.waiting
        .as_ref()
        .is_none_or(|w| w.started_tick != wait.started_tick)
    {
        return Ok(());
    }
    postman::observe(&mut r, &[status]);
    if !r.members.last().unwrap().active() {
        if let Some(group) = &wait.group {
            let path = dir.join(group);
            let mut g = board::read_state(&path)?;
            if !g.done() {
                g.finish("stopped");
                board::save(&path, &g)?;
            }
            report_group(top, &mut r, group, &g)?;
        }
        r.finish("failed");
        return board::save(top, &r);
    }

    if let Some(group) = &wait.group {
        let path = dir.join(group);
        let g = board::read_state(&path)?;
        if g.done() {
            report_group(top, &mut r, group, &g)?;
            return board::save(top, &r);
        }
        board::save(top, &r)?;
        drop(lock);
        if postman::step(&path, &g).is_err() {
            let _lock = board::write_lock(dir)?;
            board::fail_group(&path, &mut board::read_state(&path)?)?;
        }
        return Ok(());
    }

    if awake() - wait.started_tick >= WAIT_SECONDS {
        r.resume();
    } else if let Some((name, status)) = advisor {
        let q = r.questions.last_mut().unwrap();
        if status == Status::Gone {
            q.to = None;
        } else if status == Status::Idle && !wait.sent {
            let id = r.id.strip_suffix("/top").unwrap();
            let text = format!(
                "swarm {id} 总组长第 {} 问：{}\n缺材料请直接答，要拿主意请转问用户。用 ranch swarm answer {id} {} '回答'。回答不等于用户批准。",
                q.n, q.text, q.n
            );
            let n = q.n;
            board::save(top, &r)?;
            if awake() - wait.started_tick >= WAIT_SECONDS {
                return Ok(());
            }
            let Ok(child) = corral::send(&name, &text) else {
                return Ok(());
            };
            drop(lock);
            let code = corral::receipt(child);
            let _lock = board::write_lock(dir)?;
            let mut current = board::read_state(top)?;
            if current.questions.len() == n && current.questions[n - 1].state == "waiting" {
                if code == Some(2) {
                    current.questions[n - 1].to = None;
                } else if !matches!(code, Some(7 | 8 | 10)) {
                    current.waiting.as_mut().unwrap().sent = true;
                }
                board::save(top, &current)?;
            }
            return Ok(());
        }
    }
    board::save(top, &r)
}
