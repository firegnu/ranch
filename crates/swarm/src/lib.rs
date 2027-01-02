//! The command-line discussion board. Only the postman polls corral.
mod board;
mod build;
mod corral;
mod grouped;
mod meeting;
mod postman;
mod roster;

use board::{Actor, Member, Message, Phase, Room, local, now};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::Duration,
};

const USAGE: &str = "讨论要用户点名才开。agent 可以建议，不能自己决定开讨论场。
各家免确认、不套沙箱。讨论只看材料、不改文件，分工写只动自己的 worktree，都靠提示约束，程序拦不住。
ranch swarm build --task-file <文件> [--task <编号>] [--cwd <结果 worktree>] [--agents 4] [--minutes 60] [--leader-model <模型>] [--leader-effort <强度>]
  先开组长，用户同意分法才开工计时。只有用户能批准、拒绝或改上限。
ranch swarm approve <场> <n>
ranch swarm reject <场> <n> <话>
ranch swarm limit <场> [--agents N] [--minutes M]
  组长用 ranch swarm split - 报分法、add - 加人或加活（从标准输入读 JSON）。
  give <件> <成员> <原因>、drop <件> <原因>、dismiss <成员> <原因>、request [--agents N] [--minutes M] <理由>。
  take <件>、back <件> <原因> 只收退已交未收的活。收下后修正用 add。组长还可 consult、halt <原因>、conclude。
  写的人改之前用 ranch swarm claim <路径>… 登记，没改的用 ranch swarm release <路径>… 放开。文件路径从仓库根目录写起。
  写的人用 ranch swarm done '说明' 直接交活，或用 ranch swarm done - 从标准输入读说明。
  tell、stop 可以用 场号/成员 指定一人。
ranch swarm guide
ranch swarm plan (--with <名单> | --roster <文件或 ->)
ranch swarm start <题目> (--with claude:2,codex | --roster <文件或 ->) [--cwd <目录>] [--task <编号>] [--advisor <corral 名字>] [--turns 4] [--minutes 20]
  也可以用 --file <题目.md> 代替题目。人数范围见 kinds，超过 max 自动分组，另加 Claude Code 组长和总组长。
  plan 只预览名单。分组后用 场号/g1 看第一组，场号/top 看组长会。用户只能整场追问和解散。
  --with 每种写一次，省略数量为 1。--roster 读 JSON，- 从标准输入读。
  例如 {\"members\":[{\"kind\":\"claude\",\"count\":2,\"model\":\"sonnet\"}],\"leader\":{\"effort\":\"high\"}}
  start、show 和 ls 都返回 cwd 和 task，没写 --task 时 task 为 null。解散后仍可查。
ranch swarm kinds
ranch swarm models <种类>
ranch swarm watch [<场>]
ranch swarm show [<场>] [--after N]
ranch swarm tell [<场>] <话>
ranch swarm ask [<场>] <问题>
  有结论、还没解散时可追问。开场的 agent 只在用户要求追问时用。
ranch swarm ask <场>/g2 <问题>
ranch swarm consult <问题>
  组长会讨论时总组长可用一次发言让某组再谈，或问主控或用户。每组最多再谈一次，往上问整场最多三次。
ranch swarm answer [<场>] <编号> <回答>
  用户或 --advisor 指定的主控回答。回答不代表用户批准。
ranch swarm stop [<场>]
ranch swarm close [<场>]
ranch swarm ls
ranch swarm say <话或 ->
ranch swarm conclude < 结论.md";

struct Error {
    code: u8,
    value: Value,
}

type Result<T> = std::result::Result<T, Error>;

impl Error {
    fn new(code: u8, kind: &str, message: &str) -> Self {
        Self {
            code,
            value: json!({"ok":false,"error":kind,"message":message}),
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::new(1, "io", &format!("读写失败，{e}"))
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self::new(1, "invalid_data", &format!("读不到有效的 JSON，{e}"))
    }
}

fn denied(s: &str) -> Error {
    Error::new(4, "denied", s)
}
fn missing(s: &str) -> Error {
    Error::new(3, "not_found", s)
}
fn usage(s: &str) -> Error {
    Error::new(2, "usage", s)
}

// Status and model lists can both exceed a pipe buffer while we wait for exit.
fn capture(cmd: &mut Command, seconds: u64) -> io::Result<(Option<i32>, Vec<u8>)> {
    let mut out = tempfile::tempfile()?;
    let mut child = cmd.stdout(out.try_clone()?).spawn()?;
    let until = board::awake() + seconds as f64;
    let code = loop {
        if let Some(status) = child.try_wait()? {
            break status.code();
        }
        if board::awake() >= until {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(10));
    };
    out.rewind()?;
    let mut bytes = Vec::new();
    out.read_to_end(&mut bytes)?;
    Ok((code, bytes))
}

pub fn run(args: &[&str]) -> u8 {
    let (code, value) = match execute(args) {
        Ok(Value::Null) => return 0,
        Ok(v) => (0, v),
        Err(e) => (e.code, e.value),
    };
    if writeln!(io::stdout().lock(), "{value}").is_err() {
        return 1;
    }
    code
}

fn execute(args: &[&str]) -> Result<Value> {
    match args {
        ["--help" | "-h"] => return Ok(json!({"ok":true,"usage":USAGE})),
        [.., "--help" | "-h"] => return Err(usage(USAGE)),
        ["guide"] => {
            io::stdout().lock().write_all(include_bytes!("guide.md"))?;
            return Ok(Value::Null);
        }
        ["kinds"] => return Ok(roster::kinds()),
        ["plan", "--with", names] => return Ok(roster::Roster::parse(Some(names), None)?.plan()),
        ["plan", "--roster", file] => return Ok(roster::Roster::parse(None, Some(file))?.plan()),
        ["plan", ..] => return Err(usage("请用 --with 或 --roster 指定一份名单，二选一")),
        ["models", kind] => return roster::models(kind),
        _ => {}
    }
    let home = env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .ok_or_else(|| Error::new(1, "home", "找不到主目录"))?;
    let root = PathBuf::from(home).join(".ranch/swarm");
    let who = Actor::current()?;
    // The task copy exists before corral start. An early leader command
    // will wait on the write lock for its instance to be published.
    if let [
        "say" | "conclude" | "consult" | "split" | "add" | "give" | "drop" | "dismiss" | "request"
        | "claim" | "release" | "done" | "take" | "back" | "halt",
        ..,
    ] = args
        && let Some(id) = who.room()
        && root.join(id).join("task.md").is_file()
    {
        return build::participant(&root.join(id), &who, args);
    }
    match args {
        ["__stop_build", id] if who.instance.is_none() => {
            build::stop_lost(&board::resolve(&root, Some(id))?)
        }
        ["approve" | "reject" | "limit", id, rest @ ..] => {
            if who.instance.is_some() {
                return Err(denied("只有用户能同意、拒绝或改上限"));
            }
            let dir = board::resolve(&root, Some(id))?;
            if !dir.join(board::BUILD_STATE).is_file() {
                return Err(denied("只能用于分工场"));
            }
            build::decide(&dir, args[0], rest)
        }
        ["build" | "__build", rest @ ..] => {
            who.check(&root, None)?;
            if args[0] == "build" {
                postman::launch("__build", rest)
            } else {
                build::open(&root, who, rest)
            }
        }
        ["start" | "__postman", rest @ ..] => {
            who.check(&root, None)?;
            if args[0] == "start" {
                postman::launch("__postman", rest)
            } else {
                postman::open(&root, who, Options::parse(rest)?)
            }
        }
        ["consult", question] => meeting::question(&root, &who, None, question),
        ["ask", target, question] if who.room().is_some() && target.contains('/') => {
            meeting::question(&root, &who, Some(target), question)
        }
        ["answer", ids @ .., n, answer] => {
            who.check(&root, None)?;
            let n = n
                .parse::<usize>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| usage("请指定正整数问题编号"))?;
            if answer.trim().is_empty() {
                return Err(usage("请写回答"));
            }
            let dir = select(&root, ids)?;
            if dir.join(board::BUILD_STATE).is_file() {
                return build::answer(&dir, &who, n, answer);
            }
            meeting::answer(&dir, &who, n, answer)
        }
        ["ask" | "__ask", rest @ ..] => {
            who.check(&root, None)?;
            if args[0] == "ask" {
                return postman::launch("__ask", rest);
            }
            let (question, ids) = rest.split_last().ok_or_else(|| usage("请写要追问的问题"))?;
            if question.trim().is_empty()
                || question.starts_with("--")
                || (ids.is_empty() && board::resolve(&root, Some(question)).is_ok())
            {
                return Err(usage(
                    "请用 ranch swarm ask [<场>] <问题>，问题不能以 -- 开头",
                ));
            }
            // A meeting is part of its parent even before its board exists.
            if let [id] = ids
                && let Some(parent) = id.strip_suffix("/top")
            {
                let dir = board::resolve(&root, Some(parent))?;
                if !board::is_overview(&dir) {
                    return Err(missing("找不到这一场"));
                }
                return Err(denied("请用 ask 追问整场，不能直接追问组长会"));
            }
            postman::ask(&select(&root, ids)?, who, question)
        }
        ["ls"] => {
            let mut swarms = Vec::new();
            for r in board::list(&root)? {
                let dir = root.join(&r.id);
                swarms.push(if r.group_count.is_some() {
                    grouped::summary(&dir, &r)?
                } else {
                    r.summary(board::postman(&dir, &r)?)
                });
            }
            Ok(json!({"ok":true,"swarms":swarms}))
        }
        ["show" | "watch", rest @ ..] => {
            let (ids, after) = match rest {
                [ids @ .., "--after", n] if args[0] == "show" => {
                    (ids, n.parse().map_err(|_| usage("--after 需要非负整数"))?)
                }
                _ => (rest, 0),
            };
            let dir = select(&root, ids)?;
            who.check(&root, Some(&dir))?;
            if board::is_overview(&dir) {
                if args[0] == "watch" {
                    return grouped::watch(&dir);
                }
                return grouped::overview(&dir, &board::read_state(&dir)?);
            }
            if args[0] == "watch" {
                return watch(&dir);
            }
            let r = board::load(&dir)?;
            r.public(&dir, after)
        }
        [op @ ("stop" | "close" | "tell"), rest @ ..] => {
            who.check(&root, None)?;
            let (ids, text) = if *op == "tell" {
                let (text, ids) = rest.split_last().ok_or_else(|| usage("请写要插的话"))?;
                if text.trim().is_empty() {
                    return Err(usage("请写要插的话"));
                }
                (ids, *text)
            } else {
                (rest, "")
            };
            if let [id] = ids
                && let Some((parent, name)) = id.split_once('/')
            {
                if *op == "close" {
                    return Err(usage("只能整场解散"));
                }
                if *op == "stop" && name == "top" {
                    return Err(usage("不能单独停止组长会，请停整场"));
                }
                let dir = board::resolve(&root, Some(parent))?;
                if dir.join(board::BUILD_STATE).is_file() {
                    return build::manage(&dir, &who, op, Some(name), text);
                }
            }
            let dir = select(&root, ids)?;
            if dir.join(board::BUILD_STATE).is_file() {
                return build::manage(&dir, &who, op, None, text);
            }
            if *op == "close" && board::is_overview(&dir) {
                return grouped::close(&dir);
            }
            let _lock = board::write_lock(&dir)?;
            let mut r = board::load(&dir)?;
            if r.phase == Phase::Closed {
                return Err(denied("本场已解散，只能查看"));
            }
            if *op == "close" {
                if !r.done() {
                    return Err(denied("还在讨论，解散前请先 stop"));
                }
                let result = close_members(&r.id, &r.members)?;
                r.phase = Phase::Closed;
                board::save(&dir, &r)?;
                return Ok(result);
            }
            if r.done() {
                return Err(denied("本场已经结束"));
            }
            if *op == "stop" {
                if r.group_count.is_some() {
                    grouped::stop(&dir, &mut r)?;
                } else {
                    r.finish("stopped");
                    board::save(&dir, &r)?;
                }
                return Ok(json!({"ok":true,"id":r.id}));
            }
            if r.group_count.is_some() {
                return grouped::tell(&dir, &r, &who, text);
            }
            tell(&dir, &mut r, &who, text)
        }
        ["say", _] | ["conclude"] => {
            let text = match args {
                ["say", s] if *s != "-" => s.to_string(),
                _ => io::read_to_string(io::stdin())?,
            };
            let dir = root.join(who.room().ok_or_else(|| denied("你没有参加讨论"))?);
            if !dir.is_dir() {
                return Err(denied("你没有参加讨论"));
            }
            let dir = if board::is_overview(&dir) {
                grouped::destination(&dir, &who)?
            } else {
                dir
            };
            let _lock = board::write_lock(&dir)?;
            let mut r = board::load(&dir)?;
            let i = r
                .participant(&who)
                .ok_or_else(|| denied("你没有参加本场讨论"))?;
            writable(&dir, &mut r)?;
            if args[0] == "conclude" {
                return conclude(&dir, &mut r, i, &text);
            }
            if !r.members[i].can_say {
                return Err(denied("还没轮到你，或这次已经说过了"));
            }
            let text = text.trim();
            if text.is_empty() || text.chars().count() > 300 {
                return Err(denied("每条留言应为 1 到 300 字"));
            }
            let m = &mut r.members[i];
            m.can_say = false;
            m.pending = false;
            m.last_turn = board::awake();
            let from = m.id.clone();
            let role = m.role();
            if m.is_leader() && text.contains("【收场】") {
                r.wrap = true;
            }
            if !m.is_leader() && matches!(r.phase, Phase::FirstRound | Phase::Discussing) {
                r.since_leader += 1;
                r.mute = 0;
            }
            post(&dir, &mut r, from, role, text)
        }
        _ => Err(usage(USAGE)),
    }
}

fn select(root: &Path, ids: &[&str]) -> Result<PathBuf> {
    match ids {
        [] => board::resolve(root, None),
        [id] if !id.starts_with("--") => board::resolve(root, Some(id)),
        _ => Err(usage("请至多指定一个场号")),
    }
}

fn writable(dir: &Path, r: &mut Room) -> Result<()> {
    if r.done() {
        return Err(denied("本场已经结束"));
    }
    if board::postman(dir, r)? == "lost" {
        return Err(denied("邮差已经退出，请先停场"));
    }
    r.tick();
    if r.done() {
        board::save(dir, r)?;
        return Err(denied("已到最后期限"));
    }
    Ok(())
}

fn tell(dir: &Path, r: &mut Room, who: &Actor, text: &str) -> Result<Value> {
    writable(dir, r)?;
    if r.phase == Phase::Revising {
        return Err(denied("组长已开始改定，不能再插话"));
    }
    let role = who
        .role(r)
        .ok_or_else(|| denied("只有用户和开场的 agent 可以插话"))?;
    if text.contains("@组长 收场吧") || (r.is_meeting() && text.contains("@总组长 收场吧"))
    {
        r.wrap = true;
        if r.waiting.as_ref().is_some_and(|w| w.group.is_none()) {
            r.resume();
        }
    }
    post(dir, r, who.name.clone(), role, text)
}

fn post(dir: &Path, r: &mut Room, from: String, role: &str, text: &str) -> Result<Value> {
    let message = Message {
        n: r.messages.len() + 1,
        from,
        role: role.into(),
        at: now(),
        text: text.into(),
    };
    board::append(dir, r, message)
}

fn conclude(dir: &Path, r: &mut Room, i: usize, text: &str) -> Result<Value> {
    if !r.members[i].is_leader()
        || !r.members[i].pending
        || !matches!(r.phase, Phase::Concluding | Phase::Revising)
    {
        return Err(denied("只有被叫到写初稿或改定的组长能交结论"));
    }
    if text.chars().count() > 3000 {
        return Err(denied("结论最多 3000 字"));
    }
    let mut lines = text.lines().map(str::trim);
    for title in ["## 答案", "## 怎么验证的", "## 没谈拢的", "## 关键留言"] {
        if !lines.any(|line| line == title) {
            return Err(denied(
                "请按顺序写齐答案、怎么验证的、没谈拢的、关键留言四节",
            ));
        }
    }
    r.members[i].pending = false;
    if r.phase == Phase::Concluding {
        r.draft = Some(text.into());
        r.phase = Phase::Reviewing;
        r.review_started_tick = board::awake();
        r.conclude_calls = 0;
    } else {
        if r.is_meeting() {
            let parent = dir.parent().unwrap();
            grouped::finish(
                parent,
                &mut board::read_state(parent)?,
                "done",
                Some(text),
                &r.questions,
            )?;
        } else {
            r.current_mut().conclusion = Some(text.into());
        }
        r.finish("done");
    }
    board::save(dir, r)?;
    Ok(json!({"ok":true,"id":r.id}))
}

fn close_members(id: &str, members: &[Member]) -> Result<Value> {
    let (closed, failed) = corral::close(members);
    if !failed.is_empty() {
        let mut e = Error::new(1, "close_failed", "还有 agent 没关掉，请重试解散");
        e.value["id"] = json!(id);
        e.value["closed"] = json!(closed);
        e.value["failed"] = json!(failed);
        return Err(e);
    }
    Ok(json!({"ok":true,"id":id,"closed":closed,"failed":failed}))
}

struct Options {
    topic: String,
    cwd: String,
    task: Option<String>,
    advisor: Option<String>,
    roster: roster::Roster,
    turns: u32,
    minutes: u32,
}

impl Options {
    fn parse(args: &[&str]) -> Result<Self> {
        let mut args = args.iter().copied();
        let (mut topic, mut file, mut cwd, mut task) = (None, None, None, None);
        let mut advisor = None;
        let (mut names, mut roster, mut turns, mut minutes) = (None, None, None, None);
        while let Some(arg) = args.next() {
            let slot = match arg {
                "--file" => &mut file,
                "--cwd" => &mut cwd,
                "--task" => &mut task,
                "--advisor" => &mut advisor,
                "--with" => &mut names,
                "--roster" => &mut roster,
                "--turns" => &mut turns,
                "--minutes" => &mut minutes,
                s if !s.starts_with('-') && topic.is_none() => {
                    topic = Some(s);
                    continue;
                }
                _ => return Err(usage("开场参数不对，请看 ranch swarm --help")),
            };
            if slot.is_some() {
                return Err(usage("开场参数不能重复"));
            }
            *slot = Some(args.next().ok_or_else(|| usage("开场参数缺少值"))?);
        }
        let roster = roster::Roster::parse(names, roster)?;
        let topic = match (topic, file) {
            (Some(s), None) => s.into(),
            (None, Some(path)) => fs::read_to_string(path)?,
            _ => return Err(usage("请直接写题目或用 --file 指定一份题目")),
        };
        if topic.trim().is_empty() {
            return Err(usage("题目不能为空"));
        }
        if task.is_some_and(|s| s.trim().is_empty()) {
            return Err(usage("--task 不能为空"));
        }
        if advisor.is_some_and(|s| s.trim().is_empty() || s.starts_with('-')) {
            return Err(usage("--advisor 需要 corral 名字"));
        }
        let cwd = fs::canonicalize(cwd.unwrap_or("."))?;
        if !cwd.is_dir() {
            return Err(usage("--cwd 应指定目录"));
        }
        let number = |s: &str| {
            s.parse::<u32>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| usage("次数和分钟数都要用正整数"))
        };
        Ok(Self {
            topic,
            cwd: cwd.to_string_lossy().into_owned(),
            task: task.map(String::from),
            advisor: advisor.map(String::from),
            roster,
            turns: number(turns.unwrap_or("4"))?,
            minutes: number(minutes.unwrap_or("20"))?,
        })
    }
}

fn watch(dir: &Path) -> Result<Value> {
    let (mut after, mut prev, mut states) = (0, None, Vec::new());
    loop {
        let r = board::load(dir)?;
        if prev != Some(r.phase) {
            let phase = r.phase.label();
            println!(
                "swarm {} · {phase} · 已 {} 分钟 · {}",
                r.id,
                r.elapsed / 60,
                r.topic
            );
            prev = Some(r.phase);
        }
        for msg in &r.messages[after..] {
            let t = local(msg.at);
            println!(
                "#{} {} {:02}:{:02}  {}",
                msg.n, msg.from, t.tm_hour, t.tm_min, msg.text
            );
        }
        after = r.messages.len();
        if r.done() {
            if let Some(s) = r.conclusion() {
                if r.current().conclusion.is_none() {
                    println!("这次追问没谈成，下面是上一份结论");
                }
                println!("{s}");
            }
            return Ok(Value::Null);
        }
        if board::postman(dir, &r)? == "lost" {
            if r.conclusion().is_some() {
                println!("! 邮差意外退出，请先 stop 再 ask 或 close");
            } else {
                println!("! 邮差意外退出，请先 stop 再 close");
            }
            return Ok(Value::Null);
        }
        for (i, m) in r.members.iter().enumerate() {
            let left = m
                .turns_left
                .map_or(String::new(), |n| format!("（还剩 {n} 次）"));
            let line = match m.state.as_str() {
                "thinking" => format!("… {} 正在想{left}", m.id),
                "needs_you" | "stuck" => format!(
                    "! {} {}，请去处理：corral attach {}",
                    m.id,
                    m.problem.as_deref().unwrap_or(""),
                    m.agent
                ),
                "failed" | "gone" => format!("! {} {}", m.id, m.problem.as_deref().unwrap_or("")),
                _ => String::new(),
            };
            if !line.is_empty() && states.get(i) != Some(&line) {
                println!("{line}");
            }
            if i == states.len() {
                states.push(line);
            } else {
                states[i] = line;
            }
        }
        thread::sleep(Duration::from_secs(1));
    }
}
