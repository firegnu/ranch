use super::{Build, Part, State::*, git, mail, plan};
use crate::{
    Actor, Error, Options, Result,
    board::{self, Phase, Room, awake},
    corral::{self, Status},
    denied, postman, usage,
};
use serde_json::Value;
use std::{
    fs,
    io::{self, Write},
    path::Path,
    thread,
    time::Duration,
};

pub(crate) fn open(root: &Path, who: Actor, args: &[&str]) -> Result<Value> {
    let Some((path, flags)) = args.split_first() else {
        return Err(usage(crate::USAGE));
    };
    let (mut task_file, mut cwd, mut task) = (None, None, None);
    for pair in flags.chunks(2) {
        let [flag, value] = pair else {
            return Err(usage("开场参数缺少值"));
        };
        let slot = match *flag {
            "--task-file" => &mut task_file,
            "--cwd" => &mut cwd,
            "--task" => &mut task,
            _ => return Err(usage(crate::USAGE)),
        };
        if value.trim().is_empty() || slot.replace(*value).is_some() {
            return Err(usage("开场参数不能为空或重复"));
        }
    }
    let task_file = task_file.ok_or_else(|| usage("必须用 --task-file 指定任务文件"))?;
    let (minutes, roster, parts) = plan::parse(path)?;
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
    let members = options.roster.groups(&id, 1).pop().unwrap();
    let mut r = postman::new_room(id, &who, &options, members);
    r.phase = Phase::Checking;
    for m in &mut r.members {
        m.turns_left = None;
        m.state = "starting".into();
    }
    // Serialize reservation through publication, even for two simultaneous builds.
    let reservation = board::lock(root, "build.lock")?;
    let opened = (|| {
        let (repo, branch) = git::result(&r.cwd, parts.len())?;
        for old in board::list(root)? {
            if old.phase != Phase::Closed
                && let Some(b) = old.build
                && (old.cwd == r.cwd || b.parts.iter().any(|p| p.worktree.as_ref() == Some(&r.cwd)))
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
            parts: parts.into_iter().map(Part::new).collect(),
            merging: None,
            reviews: vec![],
            leader_reminders: 0,
            leader_wait: Default::default(),
            inbox: (0..=r.members.len())
                .map(|_| mail::Inbox::default())
                .collect(),
        });
        let leader = r.members.len() - 1;
        let out = start(&dir, &r, leader)?;
        register(&mut r, leader, out)?;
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
    let _ = writeln!(io::stdout().lock(), "{}", r.public("running", 0));
    drop(lock);
    serve(&dir, live)
}

fn prompt(dir: &Path, r: &Room, i: usize) -> String {
    let b = r.build();
    let m = &r.members[i];
    let mut text = format!(
        "这是 swarm {} 分工写代码。你是{}。先读仓库 AGENTS.md 和任务文件副本 {}。照仓库规矩做，你是被委派的，不再往下派，不合 main、不推送，不按名字批量杀进程，不动自己 worktree 以外的东西。编译目录各用各的，按仓库规矩用自己的分支名。命令都在前台跑完。\n分工如下，after 为要等的份号。\n",
        r.id,
        m.id,
        dir.join("task.md").display()
    );
    for (j, p) in b.parts.iter().enumerate() {
        let s = &p.spec;
        let waits: Vec<_> = b
            .parts
            .iter()
            .enumerate()
            .filter(|(_, other)| other.spec.after.contains(&(j + 1)))
            .map(|(k, _)| k + 1)
            .collect();
        text.push_str(&format!(
            "第 {} 份 {}：{} {}，文件 {:?}，after {:?}，等这份的有 {:?}。\n",
            j + 1,
            r.members[j].id,
            s.title,
            s.detail.as_deref().unwrap_or(""),
            s.files,
            s.after,
            waits
        ));
    }
    text.push_str(&format!("用 ranch swarm show {} 查进展和留言。用 ranch swarm say '话'，每条最多 300 字，只有 @ 到的人会收到，回复也要 @ 对方。留言不代表用户批准。\n",r.id));
    if m.is_leader() {
        text.push_str(&format!("你是组长，管结果分支 {}，自己不写代码、不合分支。先对照任务和当前代码核拆法，小出入用 ranch swarm files <份> <全部路径…> 调整文件范围，拆错用 ranch swarm halt '原因' 停场报主控。对得上就用 ranch swarm ready 开工。拿不准用 ranch swarm consult '问题' 问开场者，整场最多 3 问。\n", b.branch));
        text.push_str("按交活顺序一次审一份，看说明和实际提交，ranch swarm take <份> 收下或 ranch swarm back <份> '原因' 退回，同一份含冲突最多退回两次。交活后原成员退出仍能收下，要退回时这份才算没成。等邮差通知，不轮询。@ 写的人等回话时先不催你，收到回话或满十分钟后从头算空闲一分钟。\n");
        text.push_str("收齐后在结果 worktree 照任务跑一次全套检查，没收齐也检查收进来的部分。可以连续退回已收的份。直接、间接等它的份都须已结束。文件范围和未结束的份重叠时，即使原有先后，也要等对方结束再退。返工没成，结果分支里仍是退回前那版，见该份的 problem。最后用 ranch swarm conclude 从标准输入交结论，最多 3000 字，按顺序写四节。\n## 做成了什么\n## 怎么验证的\n## 没做的和拿主意的\n## 各份");
    } else {
        let p = &b.parts[i];
        text.push_str(&format!("你只做第 {} 份，在自己的分支 {} 只改 {:?}，不够用就 @组长 请他调整，遵守调整后的范围。只跑相关检查，全套由组长最后跑一次。提交后用 ranch swarm done '说明' 直接交活，或用 ranch swarm done - 从标准输入读说明，写做了什么、验证了什么、没做什么。交好就停，收到退回再改。",i+1,p.branch.as_ref().unwrap(),p.spec.files));
    }
    text
}

fn start(dir: &Path, r: &Room, i: usize) -> Result<(Value, f64)> {
    let worker = r.build().parts.get(i);
    let cwd = worker.and_then(|p| p.worktree.as_deref()).unwrap_or(&r.cwd);
    let out = corral::launch(
        &r.members[i],
        &r.id,
        cwd,
        &prompt(dir, r, i),
        worker.map(|_| format!("part={}", i + 1)),
    )?;
    // Capture each receipt before waiting for slower starts in the same batch.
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
fn start_ready(dir: &Path, r: &mut Room) -> Result<()> {
    let mut ready = Vec::new();
    for i in 0..r.build().parts.len() {
        if r.build().parts[i].state != Waiting || r.build().dependencies(i).next().is_some() {
            continue;
        }
        if r.expired() {
            return Ok(());
        }
        match git::create(r, i) {
            Ok((worktree, branch)) => {
                let p = &mut r.build_mut().parts[i];
                p.worktree = Some(worktree);
                p.branch = Some(branch);
                ready.push(i);
            }
            Err(e) => fail_start(r, i, e),
        }
        board::save(dir, r)?;
    }
    if r.expired() {
        return Ok(());
    }
    for (i, result) in parallel(ready, |i| (i, start(dir, r, i))) {
        match result.and_then(|v| register(r, i, v)) {
            Ok(()) => r.build_mut().parts[i].state = Working,
            Err(e) => {
                corral::close(&r.members[i..=i]);
                fail_start(r, i, e);
            }
        }
    }
    r.progress();
    board::save(dir, r)
}

fn fail_start(r: &mut Room, i: usize, e: Error) {
    let why = e.value["message"].as_str().unwrap_or("启动失败");
    r.members[i].problem("failed", why);
    r.fail_part(i, why.into());
}

fn observe(r: &mut Room, i: usize, status: &Status, failure: Option<String>) {
    let m = &mut r.members[i];
    if *status != Status::Idle {
        m.idle_since = None;
    }
    match status {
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
        Status::Idle if m.is_leader() => return mail::leader_idle(r, i),
        Status::Failed if m.is_leader() => {
            let why = failure.as_deref().unwrap_or("出错停下了");
            if m.state != "stuck" || m.problem.as_deref() != Some(why) {
                m.problem("stuck", why);
                r.build_mut()
                    .opener_note(format!("组长出错停下了，{why}，请检查。"));
            }
            return;
        }
        Status::Gone => m.problem("gone", "已经退出或同名重开"),
        Status::Failed => m.problem("stuck", failure.as_deref().unwrap_or("出错停下了")),
        Status::Needs(why) => m.problem("needs_you", why),
        Status::Unknown => m.problem("needs_you", "暂时查不到状态"),
        _ => {
            m.problem = None;
            m.state = if *status == Status::Idle {
                "waiting"
            } else {
                "thinking"
            }
            .into();
        }
    }
    if m.is_leader() {
        return;
    }
    let state = r.build().parts[i].state;
    if matches!(state, Submitted | Stopped | Failed | Collected) {
        return;
    }
    match status {
        Status::Gone => r.fail_part(i, "已经退出或同名重开".into()),
        Status::Failed if state == Working => {
            let why = r.members[i].problem.clone().unwrap();
            let b = r.build_mut();
            b.parts[i].set(Stuck, Some(why.clone()));
            b.leader_note(format!("第 {} 份卡住了，{why}，请检查。", i + 1));
        }
        Status::Busy if state == Stuck => {
            let p = &mut r.build_mut().parts[i];
            p.set(Working, None);
            p.reminded = false;
        }
        Status::Idle => mail::remind(r, i),
        _ => {}
    }
}

fn serve(dir: &Path, mut live: fs::File) -> Result<Value> {
    loop {
        let snapshot = board::read_state(dir)?;
        if snapshot.done() {
            break;
        }
        // Poll outside the lock. A slow status query must not serialize other agents.
        let mut agents = Vec::new();
        for (i, m) in snapshot.members.iter().enumerate() {
            if !m.instance.is_empty() && m.state != "gone" {
                agents.push((i, &m.agent, &m.instance));
            }
        }
        if let Some(instance) = &snapshot.opener_instance
            && snapshot.build().has_opener_mail()
        {
            agents.push((snapshot.members.len(), &snapshot.opened_by, instance));
        }
        let states = parallel(agents, |(i, name, instance)| {
            (
                i,
                corral::inspect(name, instance).unwrap_or((Status::Unknown, false, None)),
            )
        });
        let lock = board::write_lock(dir)?;
        let mut r = board::read_state(dir)?;
        if r.done() {
            break;
        }
        r.elapsed = (awake() - r.started_tick) as u64;
        if r.expired() {
            r.end_build(dir, "timeout")?;
            break;
        }
        let mut sends = Vec::new();
        for (i, (status, steer, failure)) in states {
            if i < r.members.len() {
                if r.members[i].state == "gone"
                    || r.build()
                        .parts
                        .get(i)
                        .is_some_and(|p| matches!(p.state, Stopped | Failed))
                {
                    continue;
                }
                observe(&mut r, i, &status, failure);
                if r.members[i].is_leader() && status == Status::Gone {
                    break;
                }
            } else if status == Status::Gone {
                for q in &mut r.questions {
                    if q.answer.is_none() {
                        q.to = None;
                    }
                }
            }
            if let Some(child) = mail::send(&mut r, i, &status, steer) {
                sends.push((i, child));
            }
        }
        let gone = r.members.last().unwrap().state == "gone";
        if gone {
            r.end_build(dir, "failed")?;
        } else if r.phase == Phase::Building {
            start_ready(dir, &mut r)?;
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
    mail::notify(&board::load(dir)?);
    live.write_all(b"exited\n")?;
    Ok(Value::Null)
}
