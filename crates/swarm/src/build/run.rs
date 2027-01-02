use super::{Build, State::*, git, mail, plan};
use crate::{
    Actor, Error, Options, Result,
    board::{self, Phase, Room, awake},
    corral::{self, Observation, Status},
    denied, postman, roster, usage,
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Write},
    path::Path,
    thread,
    time::Duration,
};

pub(crate) fn open(root: &Path, who: Actor, args: &[&str]) -> Result<Value> {
    let (mut task_file, mut cwd, mut task) = (None, None, None);
    let (mut model, mut effort) = (None, None);
    let mut limits = plan::Limits::default();
    for pair in args.chunks(2) {
        let [flag, value] = pair else {
            return Err(usage("开场参数缺少值"));
        };
        let slot = match *flag {
            "--task-file" => &mut task_file,
            "--cwd" => &mut cwd,
            "--task" => &mut task,
            "--leader-model" => &mut model,
            "--leader-effort" => &mut effort,
            "--agents" | "--minutes" => {
                limits.set(flag, value)?;
                continue;
            }
            _ => return Err(usage(crate::USAGE)),
        };
        if value.trim().is_empty() || value.starts_with("--") || slot.replace(*value).is_some() {
            return Err(usage("开场参数不能为空或重复"));
        }
    }
    let task_file = task_file.ok_or_else(|| usage("必须用 --task-file 指定任务文件"))?;
    let (agents, minutes) = limits.initial();
    plan::check_model(roster::LEADER_KIND, model, effort, board::LEADER)?;
    let roster = roster::Roster::build_leader(model.map(String::from), effort.map(String::from));
    let copy = fs::read_to_string(task_file)?;
    if copy.trim().is_empty() {
        return Err(usage("任务文件不能为空"));
    }
    let topic = copy
        .lines()
        .next()
        .unwrap()
        .trim_start_matches('#')
        .trim()
        .into();
    let cwd = fs::canonicalize(cwd.unwrap_or("."))?
        .to_str()
        .ok_or_else(|| usage("结果路径要用 UTF-8"))?
        .to_string();
    let options = Options {
        topic,
        cwd,
        roster,
        task: task.map(String::from),
        advisor: None,
        turns: 1,
        minutes,
    };
    let (id, dir) = board::create(root)?;
    let live = board::lock(&dir, "postman.lock")?;
    let lock = board::write_lock(&dir)?;
    let members = vec![options.roster.leader(&id, board::LEADER)];
    let mut r = postman::new_room(id, &who, &options, members);
    r.phase = Phase::Planning;
    // Serialize reservation through publication, even for two simultaneous builds.
    let reservation = board::lock(root, "build.lock")?;
    let opened = (|| {
        let (repo, branch) = git::result(&r.cwd)?;
        for old in board::list(root)? {
            if old.phase != Phase::Closed
                && old.build.is_some()
                && (old.cwd == r.cwd
                    || old
                        .members
                        .iter()
                        .any(|p| p.worktree.as_ref() == Some(&r.cwd)))
            {
                return Err(denied(&format!("结果 worktree 已由 {} 使用", old.id)));
            }
        }
        corral::check_parent(&r)?;
        fs::write(dir.join("task.md"), copy)?;
        r.build = Some(Build {
            before: git::Snapshot::record(&repo)?,
            repo,
            branch,
            repo_changes: vec![],
            agents,
            last_ask: 0,
            ask: None,
            warned: false,
            parts: vec![],
            branches: vec![],
            merging: None,
            reviews: vec![],
            leader_reminders: 0,
            leader_wait: Default::default(),
            inbox: vec![mail::Inbox::default()],
            opener: mail::Inbox::default(),
        });
        let out = start(&r, 0, &prompt(&dir, &r, 0, ""))?;
        register(&mut r, 0, out)?;
        board::save(&dir, &r)
    })();
    if let Err(e) = opened {
        let (_, failed) = corral::close(&r.members);
        fs::remove_dir_all(&dir)?;
        if !failed.is_empty() {
            return Err(Error::new(
                1,
                "rollback_failed",
                &format!("未确认关掉 {}", failed.join("、")),
            ));
        }
        return Err(e);
    }
    drop(reservation);
    let _ = writeln!(io::stdout().lock(), "{}", r.public(&dir, 0)?);
    drop(lock);
    serve(&dir, live)
}

fn prompt(dir: &Path, r: &Room, i: usize, job: &str) -> String {
    let b = r.build();
    let m = &r.members[i];
    let mut text = format!(
        "这是 swarm {} 分工写代码。你是{}。先读仓库 AGENTS.md 和任务文件副本 {}。遵守仓库规矩，不自行开子 agent，不合 main、不推送，不按名字批量杀进程，不动自己 worktree 以外的东西。编译目录按仓库规矩用自己的分支名。命令都在前台跑完。\n",
        r.id,
        m.id,
        dir.join("task.md").display()
    );
    text.push_str(&format!("用 ranch swarm show {} 查分工、进展和留言。用 ranch swarm say '话'，每条最多 300 字，只有 @ 到的人会收到，回复也要 @ 对方。开场者的留言不算用户同意。等邮差通知，不轮询。\n",r.id));
    if m.is_leader() {
        text.push_str(&format!("你是组长，管结果分支 {}，自己不写代码、不合分支。先看任务和代码再拆。按 ranch swarm guide 选人，最多 {} 人写、{} 分钟。文件登记由程序管，同一文件一次只归一件。几件都要改的文件，把活切小或排先后。收到文件互等的通知，由你协调谁先放开，或换人、放弃、另派。不能改任务要求，要改用 ranch swarm consult '问题' 问开场者，整场最多 3 问。\n", b.branch,b.agents,r.minutes));
        text.push_str(r#"用 ranch swarm split - 从标准输入报 JSON，例如 {"text":"先做基础","members":[{"id":"codex","kind":"codex","model":null,"effort":"high"}],"parts":[{"title":"基础","member":"codex","detail":"怎样算完","files_hint":["src/lib.rs"]},{"title":"接入","after":[1]}]}。成员 id 按种类从 codex、codex-2 依次编，离开后不复用。不要选 fable 模型或 max、ultra、persistent 强度。至少一人一件，member 可稍后派，after 写要先收下的编号。报完停下等用户同意，批准后才计时开工。
开工后用 ranch swarm add - 按同格式加活或加人，text 写原因。用 ranch swarm give <件> <成员> '原因' 派还没开始的活，drop <件> '原因' 放弃，dismiss <成员> '原因' 请走并腾出他未收的活。用户直接要求加人、换人，上限内照做，不回头问，做完用 say 在留言板回一句。超上限用 ranch swarm request [--agents N] [--minutes M] '理由' 写总数问用户，等待期间在原上限内继续。需要停场用 ranch swarm halt '原因'。
按交活顺序一次审一件，看说明和实际提交，用 ranch swarm take <件> 收下或 ranch swarm back <件> '原因' 退回。组长每件最多退两次，再有问题就换人或放弃，冲突退回不计次数。写的人退出时安排接手，交了的仍能收。收下后不能退，发现问题用 add 另加一件。
最后在结果 worktree 照任务跑一次全套检查，没收齐也检查收进来的部分。用 ranch swarm conclude 从标准输入交结论，最多 3000 字，按顺序写四节。
## 做成了什么
## 怎么验证的
## 没做的和拿主意的
## 各份"#);
    } else {
        text.push_str(job);
    }
    text
}

fn job(r: &Room, j: usize, previous: Option<String>) -> String {
    let p = &r.build().parts[j];
    let mut text = format!(
        "请做第 {} 件 {}，{}。分支 {}。文件提示 {:?}，前置件 {:?}。范围不圈死，该改的文件先用 ranch swarm claim <路径>… 登记再改。路径从仓库根目录写起，新文件也能登记。被占用就停下等通知，或用 ranch swarm say '@成员 …' 请对方顺手改。没用上的用 ranch swarm release <路径>… 放开。用 ranch swarm show {} 查看最新分工。",
        j + 1,
        p.spec.title,
        p.spec.detail.as_deref().unwrap_or(""),
        p.branch.as_deref().unwrap(),
        p.spec.files_hint,
        p.spec.after,
        r.id
    );
    if let Some(old) = previous {
        text.push_str(&format!("{old}请从最新结果重写，旧代码自行查看取用。"));
    }
    text.push_str("只跑相关检查，全套由组长最后跑一次。提交后用 ranch swarm done '说明' 直接交活，或用 ranch swarm done - 从标准输入读说明，写做了什么、验证了什么、没做什么。交好就停，等退回或下一件。");
    text
}

fn start(r: &Room, i: usize, prompt: &str) -> Result<(Value, f64)> {
    let member = &r.members[i];
    let cwd = member.worktree.as_deref().unwrap_or(&r.cwd);
    let out = corral::launch(member, &r.id, cwd, prompt, None)?;
    Ok((out, awake()))
}

fn register(r: &mut Room, i: usize, (out, started_tick): (Value, f64)) -> Result<()> {
    let m = &mut r.members[i];
    m.instance = out["instance"].as_str().unwrap().into();
    if !out["sandbox"].is_null() {
        return Err(denied("启动时继承了 child-sandbox"));
    }
    m.state = "thinking".into();
    m.started_tick = Some(started_tick);
    Ok(())
}

// At most ten writers, a leader and the opener. Start all jobs before
// waiting so one slow corral command does not delay the other calls.
fn parallel<T: Send, U: Send>(items: Vec<T>, f: impl Fn(T) -> U + Sync) -> Vec<U> {
    thread::scope(|scope| {
        let f = &f;
        let jobs: Vec<_> = items
            .into_iter()
            .map(|item| scope.spawn(move || f(item)))
            .collect();
        jobs.into_iter().map(|job| job.join().unwrap()).collect()
    })
}

// Publish each path as it is created. Start all eligible agents together,
// holding the write lock until their identities are known to stop and done.
fn start_ready(dir: &Path, r: &mut Room, idle: &[usize]) -> Result<()> {
    let mut ready = vec![];
    for i in 1..r.members.len() {
        if r.expired() {
            break;
        }
        let m = &r.members[i];
        if !m.active() || r.current_part(i).is_some() {
            continue;
        }
        let b = r.build();
        let Some(j) = b.parts.iter().position(|p| p.assigned(&m.id) && b.ready(p)) else {
            continue;
        };
        if !m.instance.is_empty() {
            // A delivery can wake an idle writer. Its letter stays queued until receipt.
            if matches!(m.state.as_str(), "stuck" | "needs_you") {
                if let Some(why) = m.problem.clone() {
                    r.build_mut().blocked(j, &why);
                }
                continue;
            }
            if !idle.contains(&i) || !b.inbox[i].is_empty() {
                continue;
            }
        }
        let previous = r.previous(j);
        if let Err(e) = git::create(r, i, j) {
            let why = e.value["message"].as_str().unwrap_or("开分支失败");
            let b = r.build_mut();
            if b.blocked(j, why) {
                b.inbox[i].push(mail::Letter::Blocked(j));
            }
            continue;
        }
        let job = job(r, j, previous);
        r.members[i].idle_since = None;
        if r.members[i].instance.is_empty() {
            ready.push((i, j, prompt(dir, r, i, &job)));
        } else {
            let b = r.build_mut();
            b.parts[j].set(Working, None);
            b.inbox[i].push(mail::Letter::Job(j, b.parts[j].submissions, job));
        }
        board::save(dir, r)?;
    }
    if !r.expired() {
        for (i, j, result) in parallel(ready, |(i, j, text)| (i, j, start(r, i, &text))) {
            match result.and_then(|out| register(r, i, out)) {
                Ok(()) => r.build_mut().parts[j].set(Working, None),
                Err(e) => {
                    corral::close(&r.members[i..=i]);
                    let why = e.value["message"].as_str().unwrap_or("启动失败");
                    r.leave(i, false, why);
                    r.build_mut().opener_note(why.into());
                }
            }
        }
    }
    board::save(dir, r)
}

impl Build {
    fn blocked(&mut self, j: usize, why: &str) -> bool {
        if self.parts[j].problem.as_deref() == Some(why) {
            return false;
        }
        self.parts[j].problem = Some(why.into());
        self.leader_note(format!("第 {} 件暂时不能开工，{why}", j + 1));
        true
    }
}

fn observe(r: &mut Room, i: usize, poll: &Observation) {
    let m = &mut r.members[i];
    m.recent_input = poll.recent_input;
    if !poll.idle() {
        m.idle_since = None;
    }
    match poll.status {
        Status::Starting if m.started_tick.is_none_or(|t| awake() - t >= 30.) => {
            let why = "还没启动好，请检查信任框";
            m.problem("needs_you", why);
            // Consume the timer once. Keep showing the problem while still starting.
            if m.started_tick.take().is_some() {
                let note = format!("{} {why}，请查看 {}。", m.id, m.agent);
                r.build_mut().opener_note(note);
            }
            return;
        }
        Status::Idle if m.is_leader() && !poll.recent_input => return mail::leader_idle(r, i),
        Status::Failed if m.is_leader() => {
            let why = poll.failure.as_deref().unwrap_or("出错停下了");
            if m.state != "stuck" || m.problem.as_deref() != Some(why) {
                m.problem("stuck", why);
                r.build_mut()
                    .opener_note(format!("组长出错停下了，{why}，请检查。"));
            }
            return;
        }
        Status::Gone if !m.is_leader() => return r.leave(i, false, "已经退出或同名重开"),
        Status::Gone => m.problem("gone", "已经退出或同名重开"),
        Status::Failed => m.problem("stuck", poll.failure.as_deref().unwrap_or("出错停下了")),
        Status::Needs(why) => m.problem("needs_you", why),
        Status::Unknown => m.problem("needs_you", "暂时查不到状态"),
        _ => {
            m.activity(poll.status == Status::Idle);
            if poll.recent_input {
                return;
            }
        }
    }
    if m.is_leader() {
        return;
    }
    let Some(j) = r.current_part(i) else {
        return;
    };
    let state = r.build().parts[j].state;
    if state == Submitted {
        return;
    }
    match poll.status {
        Status::Failed if state == Working => {
            let why = r.members[i].problem.clone().unwrap();
            let b = r.build_mut();
            b.parts[j].set(Stuck, Some(why.clone()));
            b.leader_note(format!("第 {} 份卡住了，{why}，请检查。", j + 1));
        }
        Status::Busy if state == Stuck => {
            let p = &mut r.build_mut().parts[j];
            p.set(Working, None);
            p.reminded = false;
        }
        Status::Idle => mail::remind(r, i, j),
        _ => {}
    }
}

// Take the lost postman's lock before publishing the end of the build. As on
// open, the caller only waits for the first line, not the opener's receipt.
pub(crate) fn stop_lost(dir: &Path) -> Result<Value> {
    let lock = board::write_lock(dir)?;
    let mut r = board::load(dir)?;
    if r.build.is_none() || r.done() || board::postman(dir, &r)? != "lost" {
        return Err(denied("只能接手停止邮差已退出的分工场"));
    }
    let live = board::lock(dir, &r.current().lock_name())?;
    r.end_build(dir, "stopped", false)?;
    drop(lock);
    let _ = writeln!(io::stdout().lock(), "{}", json!({"ok":true,"id":r.id}));
    postman::notify(dir, 1, live)
}

fn serve(dir: &Path, live: fs::File) -> Result<Value> {
    loop {
        let snapshot = board::read_state(dir)?;
        if snapshot.done() {
            break;
        }
        // Poll outside the lock. A slow status query must not serialize other agents.
        let mut agents = Vec::new();
        for (i, m) in snapshot.members.iter().enumerate() {
            if !m.instance.is_empty() && m.active() {
                agents.push((Some(i), &m.agent, &m.instance));
            }
        }
        if let Some(instance) = &snapshot.opener_instance
            && snapshot.build().has_opener_mail()
        {
            agents.push((None, &snapshot.opened_by, instance));
        }
        let mut states = parallel(agents, |(i, name, instance)| {
            (i, corral::status(name, instance))
        });
        // Decide whether to remind an idle leader using this poll's writer states.
        if matches!(states.first(), Some((Some(0), poll)) if poll.idle()) {
            states.rotate_left(1);
        }
        let lock = board::write_lock(dir)?;
        let mut r = board::read_state(dir)?;
        if r.done() {
            break;
        }
        r.elapsed = r.build_seconds() as u64;
        if r.expired() {
            r.end_build(dir, "timeout", false)?;
            break;
        }
        if r.phase != Phase::Planning
            && !r.build().warned
            && r.elapsed + 600 >= u64::from(r.minutes) * 60
        {
            let minutes = r.minutes;
            let b = r.build_mut();
            b.warned = true;
            b.inbox[0].push(mail::Letter::Time(minutes));
        }
        let mut idle = Vec::new();
        let mut sends = Vec::new();
        for (i, poll) in states {
            if let Some(i) = i {
                if !r.members[i].active() {
                    continue;
                }
                observe(&mut r, i, &poll);
                if poll.idle() {
                    idle.push(i);
                }
                if r.members[i].is_leader() && poll.status == Status::Gone {
                    break;
                }
            } else if poll.status == Status::Gone {
                for q in &mut r.questions {
                    if q.answer.is_none() {
                        q.to = None;
                    }
                }
            }
            if let Some(child) = mail::send(&mut r, i, &poll) {
                sends.push((i, child));
            }
        }
        let gone = r.members[0].state == "gone";
        if gone {
            r.end_build(dir, "failed", false)?;
        } else if r.phase == Phase::Building {
            start_ready(dir, &mut r, &idle)?;
        } else {
            board::save(dir, &r)?;
        }
        drop(lock);
        if !sends.is_empty() {
            let receipts = parallel(sends, |(i, child)| (i, corral::receipt(child)));
            let _lock = board::write_lock(dir)?;
            let mut latest = board::read_state(dir)?;
            if !latest.done() {
                for (i, code) in receipts {
                    mail::receipt(&mut latest, i, code);
                }
                board::save(dir, &latest)?;
            }
        }
        if gone {
            break;
        }
        thread::sleep(Duration::from_millis(500));
    }
    postman::notify(dir, 1, live)
}
