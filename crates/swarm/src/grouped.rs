//! A single postman owns the swarm. Boards keep their own messages and turns,
//! and share the write lock so stop, delivery and the meeting handoff agree.
use crate::{
    Actor, Options, Result,
    board::{self, Member, Message, Phase, Room, awake, now},
    corral::{self, Status},
    denied, postman,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

fn groups(dir: &Path, root: &Room) -> impl Iterator<Item = PathBuf> {
    (1..=root.group_count.unwrap()).map(move |n| dir.join(format!("g{n}")))
}

fn meeting(dir: &Path) -> Option<PathBuf> {
    let top = dir.join("top");
    top.join("state.json").is_file().then_some(top)
}

pub(crate) fn prepare(
    dir: &Path,
    root: &mut Room,
    who: &Actor,
    options: &Options,
    groups: Vec<Vec<Member>>,
) -> Result<()> {
    root.group_count = Some(groups.len());
    root.phase = Phase::Groups;
    for (i, mut members) in groups.into_iter().enumerate() {
        let name = format!("g{}", i + 1);
        let path = dir.join(&name);
        fs::create_dir(&path)?;
        for member in &mut members {
            member.state = "starting".into();
        }
        let group = postman::new_room(format!("{}/{name}", root.id), who, options, members);
        board::save(&path, &group)?;
    }
    Ok(())
}

fn open_group(dir: &Path) -> Result<()> {
    // The opening lock covers the gap from the stop check to persisting the
    // instance. Neither show nor stop needs to wait for corral start.
    let opening = board::lock(dir, "opening.lock")?;
    let initial = board::read_state(dir)?;
    for (i, member) in initial.members.iter().enumerate() {
        if board::read_state(dir)?.done() {
            return Ok(());
        }
        let result = corral::start(&initial, member);
        let lock = board::write_lock(dir)?;
        let mut group = board::read_state(dir)?;
        let stopped = group.done();
        let m = &mut group.members[i];
        let mut reclaim = false;
        match result {
            Ok(v) => {
                m.instance = v["instance"].as_str().unwrap().into();
                if stopped || !v["sandbox"].is_null() {
                    m.problem(
                        "failed",
                        if stopped {
                            "开场已停止"
                        } else {
                            "继承了 child-sandbox"
                        },
                    );
                    reclaim = true;
                } else {
                    m.state = if m.is_leader() { "waiting" } else { "thinking" }.into();
                }
            }
            Err(_) => m.problem("failed", "没能启动"),
        }
        if !stopped && i + 1 == group.members.len() && !postman::can_continue(&group) {
            group.finish("failed");
        }
        board::save(dir, &group)?;
        drop(lock);
        if reclaim {
            corral::close(&group.members[i..=i]);
        }
    }
    drop(opening);
    postman::discuss(dir, 1)
}

pub(crate) fn run(dir: &Path, root: &Room, who: &Actor, options: &Options) -> Result<()> {
    thread::scope(|scope| {
        let workers: Vec<_> = groups(dir, root)
            .map(|path| scope.spawn(move || open_group(&path)))
            .collect();
        for worker in workers {
            worker.join().unwrap()?;
        }
        Ok::<_, crate::Error>(())
    })?;

    if board::read_state(dir)?.done() {
        return Ok(());
    }
    let chief = &root.members[0];
    let status = corral::status(&chief.agent, &chief.instance);
    let lock = board::write_lock(dir)?;
    let mut root = board::read_state(dir)?;
    if root.done() {
        return Ok(());
    }
    let mut completed = Vec::new();
    for path in groups(dir, &root) {
        let group = board::read_state(&path)?;
        if group.conclusion().is_some() {
            completed.push(group);
        }
    }
    if completed.is_empty() || matches!(status, Status::Gone | Status::Failed) {
        return finish(dir, &mut root, "failed", None);
    }
    if completed.len() == 1 {
        return finish(dir, &mut root, "done", completed[0].conclusion());
    }

    let top = dir.join("top");
    fs::create_dir(&top)?;
    let mut meeting = postman::new_room(format!("{}/top", root.id), who, options, Vec::new());
    meeting.minutes = 15;
    meeting.turns = 3;
    meeting.phase = Phase::Discussing;
    for group in completed {
        let name = group.id.split_once('/').unwrap().1;
        let mut rep = group.members.last().unwrap().clone();
        rep.id = name.into();
        rep.turns_left = Some(meeting.turns);
        rep.seen = 0;
        rep.last_turn = 0.;
        rep.idle_since = None;
        rep.retry_at = 0.;
        meeting.members.push(rep);
        let msg = Message {
            n: meeting.messages.len() + 1,
            from: name.into(),
            role: "conclusion".into(),
            at: now(),
            text: group.conclusion().unwrap().into(),
        };
        board::write_message(&top, &mut meeting, msg)?;
    }
    meeting.members.push(chief.clone());
    board::save(&top, &meeting)?;
    root.phase = Phase::Meeting;
    board::save(dir, &root)?;
    drop(lock);

    postman::discuss(&top, 1)?;
    let _lock = board::write_lock(dir)?;
    let mut root = board::read_state(dir)?;
    if !root.done() {
        let meeting = board::read_state(&top)?;
        finish(
            dir,
            &mut root,
            meeting.first.end_reason.as_deref().unwrap(),
            None,
        )?;
    }
    Ok(())
}

// Called under the shared lock, together with the chief's final submission.
pub(crate) fn finish(dir: &Path, root: &mut Room, reason: &str, text: Option<&str>) -> Result<()> {
    if let Some(text) = text {
        let mut missing = Vec::new();
        for path in groups(dir, root) {
            let group = board::read_state(&path)?;
            if group.conclusion().is_none() {
                missing.push(group.id.split_once('/').unwrap().1.to_owned());
            }
        }
        root.first.conclusion = Some(if missing.is_empty() {
            text.into()
        } else {
            format!("未谈成的组：{}\n{text}", missing.join("、"))
        });
    }
    root.elapsed = (awake() - root.started_tick) as u64;
    root.finish(reason);
    board::save(dir, root)
}

fn home_board(dir: &Path, who: &Actor) -> Result<PathBuf> {
    let name = who
        .name
        .split('/')
        .nth(2)
        .filter(|s| board::valid_board(s))
        .ok_or_else(|| denied("你没有参加本场讨论"))?;
    Ok(dir.join(name))
}

pub(crate) fn check(dir: &Path, who: &Actor, target: Option<&Path>) -> Result<()> {
    let Some(target) = target else {
        return Err(denied("参加者不能开场、插话、追问、叫停或解散"));
    };
    let home = home_board(dir, who)?;
    if target != home && target != dir.join("top") {
        return Err(denied("不能查看这块留言板"));
    }
    let board = board::read_state(target)?;
    if board.participant(who).is_none() || board.phase == Phase::FirstRound {
        return Err(denied("尚未说完第一条，或你没有参加这块留言板的讨论"));
    }
    Ok(())
}

pub(crate) fn destination(dir: &Path, who: &Actor) -> Result<PathBuf> {
    if let Some(top) = meeting(dir)
        && board::read_state(&top)?.participant(who).is_some()
    {
        return Ok(top);
    }
    let home = home_board(dir, who)?;
    if !home.join("state.json").is_file() {
        return Err(denied("你还没有参加讨论"));
    }
    // An early first reply may race the start receipt.
    let _opening = board::lock(&home, "opening.lock")?;
    Ok(home)
}

fn brief(path: &Path) -> Result<Value> {
    let r = board::load(path)?;
    let members: Vec<_> = r.members.iter().map(|m| json!({
        "id":m.id,"role":m.role(),"kind":m.kind(),"agent":m.agent,"state":m.state,"problem":m.problem
    })).collect();
    Ok(
        json!({"id":r.id,"phase":r.phase,"end_reason":r.first.end_reason,
        "postman":board::postman(path,&r)?,"started_at":r.first.started_at,"ended_at":r.first.ended_at,
        "last_n":r.messages.len(),"has_conclusion":r.first.end_reason.as_deref()==Some("done"),"members":members}),
    )
}

pub(crate) fn overview(dir: &Path, root: &Room) -> Result<Value> {
    let mut out = root.public(board::postman(dir, root)?, 0);
    if !root.done() {
        out["elapsed"] = json!((awake() - root.started_tick) as u64);
    }
    out["groups"] = Value::Array(
        groups(dir, root)
            .map(|path| brief(&path))
            .collect::<Result<_>>()?,
    );
    out["meeting"] = meeting(dir)
        .map(|path| brief(&path))
        .transpose()?
        .unwrap_or_default();
    Ok(out)
}

pub(crate) fn summary(dir: &Path, root: &Room) -> Result<Value> {
    let mut summary = root.summary(board::postman(dir, root)?);
    let mut names = Vec::new();
    for (i, path) in groups(dir, root).enumerate() {
        for member in board::read_state(&path)?.members {
            names.push(format!("g{}/{}", i + 1, member.id));
        }
    }
    names.push(root.members[0].id.clone());
    summary["members"] = json!(names);
    summary["groups"] = json!(root.group_count);
    Ok(summary)
}

pub(crate) fn watch(dir: &Path) -> Result<Value> {
    let mut previous = Vec::new();
    loop {
        let root = board::read_state(dir)?;
        let elapsed = if root.done() {
            root.elapsed
        } else {
            (awake() - root.started_tick) as u64
        };
        let mut lines = vec![format!(
            "swarm {} · {} · 已 {} 分钟 · {}",
            root.id,
            root.phase.label(),
            elapsed / 60,
            root.topic
        )];
        for path in groups(dir, &root).chain(meeting(dir)) {
            let r = board::load(&path)?;
            let outcome = if r.first.end_reason.as_deref() == Some("done") {
                " · 已交结论"
            } else if r.done() {
                " · 没谈成"
            } else {
                ""
            };
            lines.push(format!(
                "{} · {} · {} 条留言{outcome}",
                r.id,
                r.phase.label(),
                r.messages.len()
            ));
            for m in r.members {
                if let Some(problem) = m.problem {
                    lines.push(format!("! {} {problem}", m.agent));
                } else if matches!(m.state.as_str(), "starting" | "thinking") {
                    lines.push(format!(
                        "… {} {}",
                        m.id,
                        if m.state == "starting" {
                            "正在开场"
                        } else {
                            "正在想"
                        }
                    ));
                }
            }
        }
        if previous != lines {
            println!("{}", lines.join("\n"));
            previous = lines;
        }
        if root.done() {
            if let Some(text) = root.conclusion() {
                println!("{text}");
            }
            return Ok(Value::Null);
        }
        if board::postman(dir, &root)? == "lost" {
            println!("! 邮差意外退出，请先 stop 再 close");
            return Ok(Value::Null);
        }
        thread::sleep(Duration::from_secs(1));
    }
}

pub(crate) fn tell(dir: &Path, root: &Room, who: &Actor, text: &str) -> Result<Value> {
    let mut first = None;
    let mut rejection = None;
    let paths = if let Some(top) = meeting(dir) {
        vec![top]
    } else {
        groups(dir, root).collect()
    };
    for path in paths {
        let mut r = board::load(&path)?;
        if !r.done() {
            match crate::tell(&path, &mut r, who, text) {
                Ok(response) => {
                    first.get_or_insert(response);
                }
                Err(e) if e.code == 4 => rejection = Some(e),
                Err(e) => return Err(e),
            }
        }
    }
    let mut response =
        first.ok_or_else(|| rejection.unwrap_or_else(|| denied("没有还在讨论的组")))?;
    response["id"] = json!(root.id);
    Ok(response)
}

pub(crate) fn stop(dir: &Path, root: &mut Room) -> Result<()> {
    for path in groups(dir, root).chain(meeting(dir)) {
        let mut r = board::read_state(&path)?;
        if !r.done() {
            r.finish("stopped");
            board::save(&path, &r)?;
        }
    }
    finish(dir, root, "stopped", None)
}

pub(crate) fn close(dir: &Path) -> Result<Value> {
    let mut root = {
        let _lock = board::write_lock(dir)?;
        let mut root = board::read_state(dir)?;
        if !root.done() {
            let mut starting = false;
            for path in groups(dir, &root) {
                starting |= board::read_state(&path)?
                    .members
                    .iter()
                    .any(|m| m.state == "starting");
            }
            if !starting {
                return Err(denied("还在讨论，解散前请先 stop"));
            }
            stop(dir, &mut root)?;
        }
        root
    };
    // No new starts after stop. Wait outside the write lock for each worker
    // to register (and attempt to reclaim) a start that was in flight.
    for path in groups(dir, &root) {
        drop(board::lock(&path, "opening.lock")?);
    }
    let _lock = board::write_lock(dir)?;
    root = board::read_state(dir)?;
    if root.phase == Phase::Closed {
        return Err(denied("本场已解散，只能查看"));
    }
    let mut members = root.members.clone();
    for path in groups(dir, &root) {
        members.extend(board::read_state(&path)?.members);
    }
    let result = crate::close_members(&root.id, &members)?;
    for path in groups(dir, &root).chain(meeting(dir)) {
        let mut r = board::read_state(&path)?;
        r.phase = Phase::Closed;
        board::save(&path, &r)?;
    }
    root.phase = Phase::Closed;
    board::save(dir, &root)?;
    Ok(result)
}
