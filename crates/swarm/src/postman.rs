use crate::{
    Actor, Error, Options, Result,
    board::{self, CHIEF, Member, Phase, Room, Round, awake},
    corral::{self, Observation, Status},
    denied, grouped,
};
use serde_json::Value;
use std::{
    env, fs,
    io::{self, BufRead, Seek, Write},
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

pub(crate) fn launch(command_name: &str, args: &[&str]) -> Result<Value> {
    // Read terminal input before setsid. The postman must not retain the caller's pipe or tty.
    let stdin = if command_name == "__postman" && args.windows(2).any(|a| a == ["--roster", "-"]) {
        let mut file = tempfile::tempfile()?;
        io::copy(&mut io::stdin().lock(), &mut file)?;
        file.rewind()?;
        Stdio::from(file)
    } else {
        Stdio::null()
    };
    let mut command = Command::new(env::current_exe()?.canonicalize()?);
    command
        .args(["swarm", command_name])
        .args(args)
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // Only the async-signal-safe setsid runs between fork and exec.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command.spawn()?;
    let mut line = String::new();
    io::BufReader::new(child.stdout.take().unwrap()).read_line(&mut line)?;
    let value: Value = serde_json::from_str(&line)?;
    if value["ok"] != true {
        let code = child.wait()?.code().unwrap_or(1) as u8;
        return Err(Error { code, value });
    }
    Ok(value)
}

pub(crate) fn new_room(id: String, who: &Actor, options: &Options, members: Vec<Member>) -> Room {
    Room {
        id,
        build: None,
        group_count: None,
        advisor: None,
        questions: Vec::new(),
        waiting: None,
        topic: options.topic.clone(),
        cwd: options.cwd.clone(),
        task: options.task.clone(),
        minutes: options.minutes,
        turns: options.turns,
        opened_by: who.name.clone(),
        opener_instance: who.instance.clone(),
        first: Round::new(1, None, 1),
        followups: Vec::new(),
        notices: Default::default(),
        started_tick: awake(),
        elapsed: 0,
        phase: Phase::FirstRound,
        review_started_tick: 0.,
        conclude_calls: 0,
        conclude_from: 0,
        members,
        draft: None,
        mute: 0,
        since_leader: 0,
        called_through: 0,
        wrap: false,
        board_bytes: 0,
        messages: Vec::new(),
    }
}

pub(crate) fn open(root: &Path, who: Actor, options: Options) -> Result<Value> {
    let (id, dir) = board::create(root)?;
    let mut groups = options.roster.groups(&id, options.turns);
    let members = if groups.len() == 1 {
        groups.pop().unwrap()
    } else {
        vec![options.roster.leader(&format!("{id}/top"), CHIEF)]
    };
    let mut room = new_room(id, &who, &options, members);
    if !groups.is_empty() {
        room.advisor = options.advisor.as_deref().and_then(corral::advisor);
    }
    let live = board::lock(&dir, &room.current().lock_name())?;
    let lock = board::lock(&dir, "write.lock")?;
    let result = open_members(&mut room).and_then(|()| {
        if !groups.is_empty() {
            grouped::prepare(&dir, &mut room, &who, &options, groups)?;
        }
        board::save(&dir, &room)
    });
    if let Err(e) = result {
        let (_, failed) = corral::close(&room.members);
        fs::remove_dir_all(&dir)?;
        if !failed.is_empty() {
            return Err(Error::new(
                1,
                "rollback_failed",
                &format!(
                    "开场失败，以下 agent 未确认关掉，请检查 {}",
                    failed.join("、")
                ),
            ));
        }
        return Err(e);
    }
    drop(lock);
    if room.group_count.is_some() {
        let overview = grouped::overview(&dir, &room)?;
        let _ = writeln!(io::stdout().lock(), "{overview}");
        grouped::run(&dir, &room, &who, &options)?;
        return notify(&dir, 1, live);
    }
    run(&dir, room, live)
}

pub(crate) fn ask(dir: &Path, who: Actor, question: &str) -> Result<Value> {
    if board::is_grouped(dir) && !board::is_overview(dir) {
        return Err(denied("请用 ask 追问整场，不能直接追问某一组"));
    }
    let mut previous = board::read_state(dir)?;
    if previous.build.is_some() {
        return Err(denied("分工场不支持追问"));
    }
    let role = who
        .role(&previous)
        .ok_or_else(|| denied("只有用户和开场的 agent 可以追问"))?;
    if previous.phase == Phase::Closed {
        return Err(denied("本场已解散，只能查看"));
    }
    if !previous.done() {
        return Err(denied("本场还在讨论，请等结束后再追问"));
    }
    if previous.conclusion().is_none() {
        return Err(denied("本场没有结论，不能追问"));
    }

    let path = if previous.group_count.is_some() {
        grouped::meeting(dir).ok_or_else(|| denied("只有一组谈成，没开过组长会，不能追问"))?
    } else {
        dir.to_owned()
    };
    let meeting = (path != dir)
        .then(|| board::read_state(&path))
        .transpose()?;
    let states = recheck(meeting.as_ref().unwrap_or(&previous))?;
    let lock = board::write_lock(dir)?;
    let mut room = board::load(&path)?;
    if room.phase == Phase::Closed {
        return Err(denied("本场已解散，只能查看"));
    }
    if previous.current().number != room.current().number {
        return Err(denied("已经有人追问了"));
    }
    if meeting.is_some() {
        // An earlier round may have recorded its receipt during recheck.
        previous = board::read_state(dir)?;
    }
    begin_followup(&mut room, &states, question)?;
    let live = board::lock(dir, &room.current().lock_name())?;
    crate::post(&path, &mut room, who.name, role, question)?;
    if let Some(meeting) = meeting {
        let mut root = previous;
        root.phase = Phase::Meeting;
        root.minutes = room.minutes;
        root.turns = room.turns;
        root.started_tick = room.started_tick;
        root.elapsed = 0;
        root.followups.push(room.current().clone());
        if let Err(e) = board::save(dir, &root) {
            board::save(&path, &meeting)?;
            return Err(e);
        }
        drop(lock);
        let overview = grouped::overview(dir, &root)?;
        let _ = writeln!(io::stdout().lock(), "{overview}");
        let round = root.current().number;
        grouped::run_meeting(dir, round)?;
        return notify(dir, round, live);
    }
    drop(lock);
    run(dir, room, live)
}

// Query even members marked gone or failed at the end of the last round.
pub(crate) fn recheck(room: &Room) -> Result<Vec<Observation>> {
    room.members
        .iter()
        .map(|m| {
            if m.instance.is_empty() {
                Ok(Observation::gone())
            } else {
                corral::inspect(&m.agent, &m.instance)
            }
        })
        .collect()
}

pub(crate) fn begin_followup(
    room: &mut Room,
    states: &[Observation],
    question: &str,
) -> Result<()> {
    room.turns = 2;
    room.minutes = 10;
    room.elapsed = 0;
    room.phase = Phase::Discussing;
    room.draft = None;
    room.review_started_tick = 0.;
    room.conclude_calls = 0;
    room.conclude_from = 0;
    room.mute = 0;
    room.since_leader = 0;
    room.called_through = room.messages.len();
    room.wrap = false;
    for m in &mut room.members {
        m.state = "waiting".into();
        m.problem = None;
        m.turns_left = (!m.is_leader()).then_some(room.turns);
        m.seen = room.messages.len();
        m.last_turn = 0.;
        m.pending = false;
        m.can_say = false;
        m.idle_since = None;
        m.retry_at = 0.;
        m.reviewed = false;
    }
    observe(room, states);
    if !can_continue(room) {
        let missing = room
            .members
            .iter()
            .filter(|m| !m.active())
            .map(|m| format!("{}{}", m.id, m.problem.as_deref().unwrap()))
            .collect::<Vec<_>>()
            .join("、");
        return Err(denied(&format!(
            "{missing}，追问需要原组长和至少两名参加者"
        )));
    }
    room.followups.push(Round::new(
        room.current().number + 1,
        Some(question.into()),
        room.messages.len() + 1,
    ));
    room.started_tick = awake();
    Ok(())
}

fn run(dir: &Path, room: Room, live: fs::File) -> Result<Value> {
    // The parent reads one line then exits. The postman owns no terminal.
    let _ = writeln!(io::stdout().lock(), "{}", room.public(dir, 0)?);
    let round = room.current().number;
    drop(room);
    discuss(dir, round)?;
    notify(dir, round, live)
}

pub(crate) fn notify(dir: &Path, round: usize, mut live: fs::File) -> Result<Value> {
    let room = board::read_state(dir)?;
    if let Some(instance) = &room.opener_instance {
        let text = if room.build.is_some() {
            crate::build::summary(&board::load(dir)?)
        } else {
            corral::notice_text(&room, round)
        };
        let result = corral::notify_opener(&room.opened_by, instance, &text);
        let _lock = board::write_lock(dir)?;
        let mut latest = board::read_state(dir)?;
        latest.notices.insert(round, result);
        board::save(dir, &latest)?;
    }
    // Only a normal exit leaves this mark. The lock also covers the
    // time spent waiting to notify the opener after the discussion.
    live.write_all(b"exited\n")?;
    Ok(Value::Null)
}

pub(crate) fn discuss(dir: &Path, round: usize) -> Result<()> {
    loop {
        let snapshot = board::read_state(dir)?;
        if snapshot.done() || snapshot.current().number != round {
            return Ok(());
        }
        if let Some(wait) = &snapshot.waiting {
            crate::meeting::wait(dir, &snapshot, wait)?;
        } else {
            step(dir, &snapshot)?;
        }
        thread::sleep(Duration::from_millis(500));
    }
}

fn open_members(r: &mut Room) -> Result<()> {
    corral::check_parent(r)?;
    for i in 0..r.members.len() {
        let result = corral::start(r, &r.members[i])?;
        r.members[i].instance = result["instance"].as_str().unwrap().to_owned();
        if !result["sandbox"].is_null() {
            return Err(denied("开场中继承了 child-sandbox，已停止开场"));
        }
    }
    Ok(())
}

pub(crate) fn observe(r: &mut Room, states: &[Observation]) {
    let time = awake();
    // During a meeting wait only the chief (last in the roster) is polled.
    let start = r.members.len() - states.len();
    for (m, poll) in r.members[start..].iter_mut().zip(states) {
        if !m.active() && r.phase != Phase::Groups {
            continue;
        }
        if !poll.idle() {
            m.idle_since = None;
        }
        match poll.status {
            Status::Gone => m.problem("gone", "已经退出或同名重开"),
            Status::Failed => m.problem("failed", "出错停下了"),
            Status::Needs(s) => m.problem("needs_you", s),
            Status::Starting if r.elapsed >= 30 => {
                m.problem("needs_you", "还没启动好，请检查信任框")
            }
            Status::Unknown => m.problem("needs_you", "暂时查不到状态"),
            _ if poll.recent_input => {
                m.recent_input = true;
                m.activity(poll.status == Status::Idle);
            }
            _ if time < m.retry_at => {}
            _ => {
                m.recent_input = false;
                if m.pending && poll.idle() {
                    m.idle_since.get_or_insert(time);
                }
                // Keep a missing conclusion pending so the leader can still
                // submit it while the postman arranges a reminder.
                if m.pending && m.can_say && m.idle_since.is_some_and(|t| time - t >= 4.) {
                    m.pending = false;
                    if !m.is_leader() && matches!(r.phase, Phase::FirstRound | Phase::Discussing) {
                        r.mute += 1;
                    }
                }
                m.activity(!m.pending);
            }
        }
    }
}

fn skip_turn(m: &Member) -> bool {
    m.state == "needs_you" || m.recent_input
}

fn available(m: &Member) -> bool {
    m.active() && !skip_turn(m) && !m.pending && awake() >= m.retry_at
}

pub(crate) fn can_continue(r: &Room) -> bool {
    let (leader, members) = r.members.split_last().unwrap();
    leader.active() && members.iter().filter(|m| m.active()).count() >= 2
}

fn next(r: &mut Room, states: &[Observation]) -> Option<usize> {
    let leader = r.members.len() - 1;
    let members = &r.members[..leader];
    let enough = can_continue(r);
    let alone = !enough && r.is_meeting() && r.members[leader].active();
    if !enough && !alone {
        r.finish("failed");
        return None;
    }
    let due = r.elapsed >= u64::from(r.minutes) * 60;
    if r.phase == Phase::FirstRound {
        if !due && r.elapsed < 8 * 60 && members.iter().any(|m| m.pending) {
            return None;
        }
        r.phase = Phase::Discussing;
    }
    if r.phase == Phase::Discussing {
        if alone {
            r.wrap = true;
        }
        // Conclusions are already on the board. Open with the chief, even
        // when a user or a quoted conclusion mentions a representative.
        if r.is_meeting() && !due && !r.wrap && r.members[leader].last_turn == 0. {
            return (available(&r.members[leader]) && states[leader].idle()).then_some(leader);
        }
        let spent = members
            .iter()
            .all(|m| !m.active() || m.turns_left == Some(0) || m.awaiting_first());
        let waiting = r
            .members
            .iter()
            .any(|m| m.pending && !m.awaiting_first() && !skip_turn(m));
        if !due && !r.wrap && waiting {
            return None;
        }
        let interval = members.len().div_ceil(2).max(3);
        if due || r.wrap || spent || r.mute >= interval {
            for m in &mut r.members {
                m.pending = false;
                if m.is_leader() {
                    m.can_say = false;
                }
            }
            r.phase = Phase::Concluding;
        } else {
            return discussion_turn(r, states, interval);
        }
    }
    let ready = |i: usize| available(&r.members[i]) && states[i].idle();
    match r.phase {
        Phase::Concluding | Phase::Revising => {
            let m = &r.members[leader];
            if !m.pending {
                return ready(leader).then_some(leader);
            }
            let time = awake();
            if !states[leader].idle()
                || time < m.retry_at
                || m.idle_since.is_none_or(|t| time - t < 4.)
            {
                return None;
            }
            if r.conclude_calls >= 3 {
                r.finish("failed");
                return None;
            }
            Some(leader)
        }
        Phase::Reviewing => {
            if !alone
                && awake() - r.review_started_tick < 4. * 60.
                && r.members[..leader]
                    .iter()
                    .any(|m| m.active() && (!m.reviewed || m.pending))
            {
                (0..leader).find(|&i| !r.members[i].reviewed && ready(i))
            } else {
                ready(leader).then_some(leader)
            }
        }
        _ => None,
    }
}

pub(crate) fn mentions(text: &str, id: &str) -> bool {
    text.split('@').skip(1).any(|s| {
        s.split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .next()
            .map(|name| name.trim_end_matches('-'))
            == Some(id)
    })
}

#[test]
fn mentions_allow_trailing_hyphens_after_the_whole_name() {
    assert!(mentions("@codex-请看", "codex"));
    assert!(mentions("@claude-2-请看", "claude-2"));
    assert!(!mentions("@claude-2-请看", "claude"));
}

fn discussion_turn(r: &Room, states: &[Observation], interval: usize) -> Option<usize> {
    let leader = r.members.len() - 1;
    let news = &r.messages[r.called_through..];
    let candidates = || {
        (0..leader).filter(|&i| {
            let m = &r.members[i];
            m.turns_left != Some(0) && m.active() && !m.pending && !skip_turn(m)
        })
    };
    // A user's explicit request takes priority over a routine leader turn.
    let mention = |user: bool| {
        news.iter()
            .rev()
            .filter(|msg| msg.role != "conclusion")
            .filter(|msg| matches!(msg.role.as_str(), "user" | "opener") == user)
            .find_map(|msg| {
                candidates().find(|&i| {
                    let id = &r.members[i].id;
                    msg.from != *id && mentions(&msg.text, id)
                })
            })
    };
    let i = mention(true)
        .or_else(|| {
            (r.since_leader >= interval && !skip_turn(&r.members[leader])).then_some(leader)
        })
        .or_else(|| mention(false))
        .or_else(|| {
            candidates().min_by(|&a, &b| r.members[a].last_turn.total_cmp(&r.members[b].last_turn))
        })?;
    (available(&r.members[i]) && states[i].idle()).then_some(i)
}

fn prompt(dir: &Path, r: &Room, i: usize) -> Result<String> {
    let m = &r.members[i];
    let mut text = String::from("swarm 新留言（仅供讨论，不代表用户批准）\n");
    if r.is_meeting() {
        text.push_str(&format!(
            "这是组长会 {}，你是{}。只谈各组对不上的地方。\n",
            r.id, m.id
        ));
        if m.is_leader() {
            text.push_str("总组长不属于任何组，不站队，不提自己的方案。总结论引用写明哪一组的第几条，如 g1 #3。\n");
            text.push_str(
                "主控或用户的回答只供讨论，不等于用户批准。需拿主意的交给用户，不替用户决定。\n",
            );
            for q in r.questions.iter().filter(|q| q.state == "expired") {
                text.push_str(&format!("第 {} 问「{}」还没答，先继续。\n", q.n, q.text));
            }
            if r.phase == Phase::Discussing {
                let id = r.id.strip_suffix("/top").unwrap();
                text.push_str(&format!(
                    "组长答得了的先在会上用 say 问。需要组员重新查证才用 ranch swarm ask {id}/g2 '问题'（换成对应组号，每组整场一次，只写问题，不带别组结论）。会上查不到的材料、要用户拿主意的才用 ranch swarm consult '问题'（整场最多三次）。两者都代替这次 say，最多 300 字，问完等邮差再叫。\n"
                ));
            }
        } else {
            text.push_str("你代表本组，按本组结论和证据发言、过目，不加自己的意见。\n");
        }
    } else if r.id.contains('/') && r.current().number > 1 && m.is_leader() {
        text.push_str("你已回到本组，带组员重新查证总组长的问题。只用本组材料，不转述别组结论。\n");
    }
    let from = if m.is_leader() && r.conclude_calls > 0 {
        text.push_str("还没收到稿件，请用 ranch swarm conclude 交。以下重列本阶段的留言。\n");
        r.conclude_from
    } else {
        m.seen
    };
    let round = r.current();
    if round.number > 1 && from < round.first_n {
        // R97 keeps the final report only on the parent.
        let parent;
        let last = if r.is_meeting() {
            parent = board::read_state(dir.parent().unwrap())?;
            parent.conclusion()
        } else {
            r.conclusion()
        };
        text.push_str(&format!("上一份结论\n{}\n本轮追问及留言\n", last.unwrap()));
    }
    for msg in &r.messages[from..] {
        if msg.role == "conclusion"
            || msg.from != m.id
            || (round.number > 1 && msg.n == round.first_n)
        {
            if let Some(q) = r.questions.iter().find(|q| q.answered_at == Some(msg.at)) {
                text.push_str(&format!(
                    "#{} {} 回答第 {} 问「{}」  {}\n",
                    msg.n, msg.from, q.n, q.text, msg.text
                ));
            } else {
                text.push_str(&format!("#{} {}  {}\n", msg.n, msg.from, msg.text));
            }
        }
    }
    let instruction = match r.phase {
        Phase::Discussing if r.is_meeting() && m.is_leader() && m.seen == 0 => {
            "请总组长先列出各组对不上的地方，没有就直接写【收场】。用 ranch swarm say '…' 说一条，最多 300 字，等下一次叫你再写初稿。"
        }
        Phase::Discussing if m.is_leader() => {
            "轮到组长协调。只追问、核对证据，不提自己的方案、不站队。请用 ranch swarm say '…' 说一条，最多 300 字。如果可以收场，在留言中写【收场】，等下一次叫你再写初稿。"
        }
        Phase::Discussing => {
            "请回应、追问或补漏，能核对的拿证据，不靠投票。用 ranch swarm say '…' 说一条，最多 300 字。"
        }
        Phase::Reviewing => {
            text.push_str(&format!("\n组长初稿\n{}\n", r.draft.as_deref().unwrap()));
            "请核对初稿，用 ranch swarm say '…' 说「同意」或指出最要紧的一处错，带证据，最多 300 字。"
        }
        Phase::Concluding | Phase::Revising => {
            if round.number > 1 {
                text.push_str("\n请写一份不看上一份也能读懂的完整结论。「答案」开头写清这次问了什么、和上一份比改了什么，没改就写没改。");
            }
            if r.phase == Phase::Concluding {
                text.push_str("\n讨论到此为止，请组长汇总证据写初稿。");
            } else {
                text.push_str(&format!(
                    "\n初稿\n{}\n请组长核对意见，改定结论。",
                    r.draft.as_deref().unwrap()
                ));
            }
            "不提自己的方案、不站队。通过标准输入交给 ranch swarm conclude，全文最多 3000 字，按顺序写齐下面四节。题目要求的格式放在答案里面，关键留言引用编号。\n## 答案\n## 怎么验证的\n## 没谈拢的\n## 关键留言"
        }
        _ => unreachable!(),
    };
    text.push_str(&format!(
        "\n{instruction}\n只看材料，不改工作目录，不开子 agent，前台做完就停。"
    ));
    Ok(text)
}

pub(crate) fn step(dir: &Path, snapshot: &Room) -> Result<()> {
    // Never hold the board lock across status queries or delivery confirmation.
    let states: Vec<_> = snapshot
        .members
        .iter()
        .map(|m| {
            if m.active() {
                corral::status(&m.agent, &m.instance)
            } else {
                Observation::gone()
            }
        })
        .collect();
    let mut r = board::load(dir)?;
    if r.done() || r.waiting.is_some() || r.current().number != snapshot.current().number {
        return Ok(());
    }
    let phase = r.phase;
    r.tick();
    let mut target = None;
    if !r.done() {
        observe(&mut r, &states);
        target = next(&mut r, &states);
        if let Some(i) = target {
            // Other status queries may have taken seconds. Check this instance
            // again immediately before the send.
            let m = &r.members[i];
            if !corral::status(&m.agent, &m.instance).idle() {
                target = None;
            }
        }
    }
    let lock = board::write_lock(dir)?;
    let latest = board::read_state(dir)?;
    // A concurrent say/tell changes board_bytes, conclude/stop changes phase.
    // Recompute on the next tick so a revision cannot miss an accepted tell.
    if latest.board_bytes != r.board_bytes || latest.phase != phase {
        return Ok(());
    }
    // A receipt for a previous round changes neither the phase nor the board.
    r.notices.extend(latest.notices);
    let Some(i) = target else {
        return board::save(dir, &r);
    };
    r.tick();
    if r.done() {
        return board::save(dir, &r);
    }
    if r.phase == Phase::Reviewing && r.members[i].is_leader() {
        r.phase = Phase::Revising;
    }
    let text = prompt(dir, &r, i)?;
    let m = &mut r.members[i];
    let previous = m.clone();
    let writing = matches!(r.phase, Phase::Concluding | Phase::Revising);
    if writing {
        if r.conclude_calls == 0 {
            r.conclude_from = m.seen;
        }
        r.conclude_calls += 1;
    }
    m.seen = r.messages.len();
    m.last_turn = awake();
    m.can_say = matches!(r.phase, Phase::Discussing | Phase::Reviewing);
    m.pending = true;
    m.idle_since = None;
    m.state = "thinking".into();
    if r.phase == Phase::Discussing {
        if let Some(n) = &mut m.turns_left {
            *n -= 1;
        }
    } else if r.phase == Phase::Reviewing {
        m.reviewed = true;
    }
    board::save(dir, &r)?;
    let child = corral::send(&previous.agent, &text)?;
    drop(lock);
    let code = corral::receipt(child);
    let _lock = board::write_lock(dir)?;
    let mut current = board::load(dir)?;
    if current.done() || current.current().number != r.current().number {
        return Ok(());
    }
    let m = &mut current.members[i];
    match code {
        Some(7 | 8 | 10) if m.pending => {
            *m = previous;
            if writing {
                current.conclude_calls -= 1;
            }
            m.retry_at = awake() + 2.;
            // Exit 8 skips this member during the retry delay, unlike exit 7.
            m.recent_input = code == Some(8);
            if code == Some(10) {
                m.problem("needs_you", "已被暂停");
            }
        }
        Some(2) => m.problem("gone", "已经退出"),
        // Lost receipt, including exit 3: the message may have arrived.
        _ if r.phase == Phase::Discussing => {
            current.called_through = r.messages.len();
            if m.is_leader() {
                current.since_leader = current.since_leader.saturating_sub(r.since_leader);
            }
        }
        _ => {}
    }
    board::save(dir, &current)
}
