use crate::{Result, denied, missing};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env,
    fs::{self, File, TryLockError},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::SystemTime,
};

pub(crate) const BUILD_STATE: &str = "build2.json";
pub(crate) const LEADER: &str = "组长";
pub(crate) const CHIEF: &str = "总组长";

pub(crate) fn now() -> f64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
}

// Both clocks exclude suspend. The wall clock is only for display.
pub(crate) fn awake() -> f64 {
    #[cfg(target_os = "macos")]
    let clock = libc::CLOCK_UPTIME_RAW;
    #[cfg(not(target_os = "macos"))]
    let clock = libc::CLOCK_MONOTONIC;
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    assert_eq!(unsafe { libc::clock_gettime(clock, &mut t) }, 0);
    t.tv_sec as f64 + t.tv_nsec as f64 * 1e-9
}

pub(crate) fn local(at: f64) -> libc::tm {
    let mut time = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&(at as libc::time_t), &mut time) };
    time
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Phase {
    Planning,
    Building,
    Finishing,
    Groups,
    Meeting,
    FirstRound,
    Discussing,
    Concluding,
    Reviewing,
    Revising,
    Ended,
    Closed,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Planning => "组长拟分法",
            Self::Building => "分工写代码",
            Self::Finishing => "检查和写结论",
            Self::Groups => "各组讨论",
            Self::Meeting => "组长会",
            Self::FirstRound => "各说第一条",
            Self::Discussing => "讨论中",
            Self::Concluding => "组长写初稿",
            Self::Reviewing => "各家过目",
            Self::Revising => "组长改定",
            Self::Ended => "已结束",
            Self::Closed => "已解散",
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct Member {
    pub id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub agent: String,
    pub instance: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    pub state: String,
    pub problem: Option<String>,
    pub turns_left: Option<u32>,
    pub seen: usize,
    pub last_turn: f64,
    pub pending: bool,
    pub can_say: bool,
    pub idle_since: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_tick: Option<f64>,
    pub retry_at: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recent_input: bool,
    pub reviewed: bool,
}

impl Member {
    pub fn new(
        room: &str,
        id: &str,
        turns: u32,
        model: Option<String>,
        effort: Option<String>,
    ) -> Self {
        let leader = matches!(id, LEADER | CHIEF);
        let suffix = if leader { "leader" } else { id };
        Self {
            id: id.into(),
            model,
            effort,
            agent: format!("swarm/{room}/{suffix}"),
            instance: String::new(),
            worktree: None,
            state: if leader { "waiting" } else { "thinking" }.into(),
            problem: None,
            turns_left: (!leader).then(|| turns - 1),
            seen: 0,
            last_turn: 0.,
            pending: !leader,
            can_say: !leader,
            idle_since: None,
            started_tick: None,
            retry_at: 0.,
            recent_input: false,
            reviewed: false,
        }
    }

    pub fn kind(&self) -> &str {
        if self.agent.ends_with("/leader") {
            crate::roster::LEADER_KIND
        } else {
            self.id
                .rsplit_once('-')
                .filter(|(_, n)| n.parse::<usize>().is_ok())
                .map_or(&self.id, |(kind, _)| kind)
        }
    }

    pub fn role(&self) -> &'static str {
        if self.is_leader() { "leader" } else { "member" }
    }

    pub fn is_leader(&self) -> bool {
        matches!(self.id.as_str(), LEADER | CHIEF)
    }

    pub fn active(&self) -> bool {
        !matches!(self.state.as_str(), "failed" | "gone" | "dismissed")
    }

    pub fn awaiting_first(&self) -> bool {
        // The opening prompt is the only call made before last_turn is set.
        self.pending && self.last_turn == 0.
    }

    pub fn problem(&mut self, state: &str, why: &str) {
        self.state = state.into();
        self.problem = Some(why.into());
        if !self.active() {
            self.pending = false;
            self.can_say = false;
        }
    }

    pub fn activity(&mut self, idle: bool) {
        self.problem = None;
        self.state = if idle { "waiting" } else { "thinking" }.into();
    }

    pub fn public(&self) -> Value {
        json!({"id":self.id,"role":self.role(),"agent":self.agent,"instance":self.instance,
            "kind":self.kind(),"model":self.model,"effort":self.effort,
            "state":self.state,"problem":self.problem,"turns_left":self.turns_left})
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Message {
    pub n: usize,
    pub from: String,
    pub role: String,
    pub at: f64,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct Round {
    #[serde(rename = "round", default = "one")]
    pub number: usize,
    pub question: Option<String>,
    #[serde(default = "one")]
    pub first_n: usize,
    pub started_at: f64,
    pub ended_at: Option<f64>,
    pub end_reason: Option<String>,
    pub conclusion: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum Notice {
    Waiting,
    Sent { at: f64 },
    Unconfirmed { at: f64 },
    Gone { at: f64 },
    None,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Question {
    pub n: usize,
    pub text: String,
    pub to: Option<String>,
    pub state: String,
    pub asked_at: f64,
    pub expires_at: Option<f64>,
    pub answer: Option<String>,
    pub answered_by: Option<String>,
    pub answered_at: Option<f64>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Waiting {
    pub started_tick: f64,
    pub group: Option<String>,
    pub sent: bool,
}

fn one() -> usize {
    1
}

impl Round {
    pub fn new(number: usize, question: Option<String>, first_n: usize) -> Self {
        Self {
            number,
            question,
            first_n,
            started_at: now(),
            ended_at: None,
            end_reason: None,
            conclusion: None,
        }
    }

    pub fn lock_name(&self) -> String {
        if self.number == 1 {
            "postman.lock".into()
        } else {
            format!("postman-{}.lock", self.number)
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Room {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<crate::build::Build>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advisor: Option<(String, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<Question>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<Waiting>,
    pub topic: String,
    pub cwd: String,
    pub task: Option<String>,
    pub minutes: u32,
    pub turns: u32,
    pub opened_by: String,
    pub opener_instance: Option<String>,
    // Keep the original fields in place. A pre-R91 postman still sees
    // ended_at even if a follow-up starts before it reads the final state.
    #[serde(flatten)]
    pub first: Round,
    #[serde(default)]
    pub followups: Vec<Round>,
    // Keep delivery results by round without changing the public rounds array.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub notices: BTreeMap<usize, Notice>,
    pub started_tick: f64,
    pub elapsed: u64,
    pub phase: Phase,
    #[serde(default)]
    pub review_started_tick: f64,
    #[serde(default)]
    pub conclude_calls: u8,
    #[serde(default)]
    pub conclude_from: usize,
    pub members: Vec<Member>,
    pub draft: Option<String>,
    pub mute: usize,
    pub since_leader: usize,
    pub called_through: usize,
    pub wrap: bool,
    pub board_bytes: u64,
    #[serde(skip)]
    pub messages: Vec<Message>,
}

impl Room {
    pub fn is_meeting(&self) -> bool {
        self.id.ends_with("/top")
    }

    pub fn current(&self) -> &Round {
        self.followups.last().unwrap_or(&self.first)
    }

    pub fn current_mut(&mut self) -> &mut Round {
        self.followups.last_mut().unwrap_or(&mut self.first)
    }

    pub fn conclusion(&self) -> Option<&str> {
        self.followups
            .iter()
            .rev()
            .chain([&self.first])
            .find_map(|round| round.conclusion.as_deref())
    }

    pub fn end_reason(&self) -> Option<&str> {
        if self.done() && !self.followups.is_empty() {
            Some("done")
        } else {
            self.current().end_reason.as_deref()
        }
    }

    pub fn done(&self) -> bool {
        self.current().ended_at.is_some()
    }

    pub fn finish(&mut self, why: &str) {
        self.resume();
        let round = self.current_mut();
        round.end_reason = Some(why.into());
        round.ended_at = Some(now());
        let number = round.number;
        if !self.id.contains('/') {
            let notice = if self.opener_instance.is_some() {
                Notice::Waiting
            } else {
                Notice::None
            };
            self.notices.insert(number, notice);
        }
        self.phase = Phase::Ended;
        for m in &mut self.members {
            m.pending = false;
            m.can_say = false;
            if m.state == "starting" {
                m.problem("failed", "开场已停止");
            } else if m.state == "thinking" {
                m.state = "waiting".into();
            }
        }
    }

    pub fn resume(&mut self) {
        if let Some(wait) = self.waiting.take() {
            self.started_tick += awake() - wait.started_tick;
            // Just like the first turn of a meeting, call the chief before
            // considering mentions or a representative's remaining turns.
            self.members.last_mut().unwrap().last_turn = 0.;
            if let Some(q) = self.questions.last_mut()
                && q.state == "waiting"
            {
                q.state = "expired".into();
            }
        }
    }

    pub fn tick(&mut self) {
        if self.waiting.is_some() {
            return;
        }
        self.elapsed = (awake() - self.started_tick) as u64;
        if self.elapsed >= u64::from(self.minutes) * 60 + 720 {
            self.finish("timeout");
        }
    }

    pub fn participant(&self, who: &Actor) -> Option<usize> {
        self.members
            .iter()
            .position(|m| who.matches(&m.agent, &m.instance))
    }

    pub fn public(&self, dir: &Path, after: usize) -> Result<Value> {
        let current = self.current();
        let postman = postman(dir, self)?;
        let mut notice = self.notices.get(&current.number);
        // The postman may have saved a receipt and exited while we read the
        // messages. Recheck just this round before reporting a lost delivery.
        let latest;
        if postman != "running" && matches!(notice, Some(Notice::Waiting)) {
            latest = read_state(dir)?;
            notice = latest.notices.get(&current.number);
        }
        let notice = match notice {
            Some(Notice::Waiting) if postman != "running" => json!({"state":"lost","at":null}),
            Some(Notice::Waiting) => json!({"state":"waiting","at":null}),
            Some(Notice::None) => json!({"state":"none","at":null}),
            result => json!(result),
        };
        let rounds: Vec<_> = std::iter::once(&self.first)
            .chain(&self.followups)
            .collect();
        let mut out = json!({"ok":true,"id":self.id,"topic":self.topic,"cwd":self.cwd,"task":self.task,
            "phase":self.phase,"end_reason":self.end_reason(),"postman":postman,"notice":notice,
            "opened_by":self.opened_by,"started_at":self.first.started_at,"ended_at":current.ended_at,
            "round":current.number,"round_started_at":current.started_at,"rounds":rounds,
            "elapsed":self.elapsed,"minutes":self.minutes,"turns":self.turns,"conclusion":self.conclusion()});
        if self.group_count.is_none() {
            out["members"] = Value::Array(self.members.iter().map(Member::public).collect());
            out["messages"] = json!(self.messages.get(after..).unwrap_or_default());
            out["last_n"] = json!(self.messages.len());
            out["draft"] = json!(self.draft);
        }
        if let Some(build) = &self.build {
            build.public(self, &mut out);
        }
        Ok(out)
    }

    pub fn summary(&self, postman: &str) -> Value {
        let current = self.current();
        let mut out = json!({"id":self.id,"topic":self.topic,"cwd":self.cwd,"task":self.task,
            "phase":self.phase,"end_reason":self.end_reason(),
            "postman":postman,"started_at":self.first.started_at,"ended_at":current.ended_at,
            "round":current.number,"round_started_at":current.started_at,
            "members":self.members.iter().map(|m|&m.id).collect::<Vec<_>>(),
            "has_conclusion":self.conclusion().is_some()});
        if let Some(build) = &self.build {
            build.summary(self, &mut out);
        }
        out
    }
}

pub(crate) struct Actor {
    pub name: String,
    pub instance: Option<String>,
}

impl Actor {
    pub fn current() -> Result<Self> {
        match (env::var("CORRAL_NAME"), env::var("CORRAL_INSTANCE")) {
            (Err(env::VarError::NotPresent), Err(env::VarError::NotPresent)) => Ok(Self {
                name: "用户".into(),
                instance: None,
            }),
            (Ok(name), Ok(instance)) if !name.is_empty() && !instance.is_empty() => Ok(Self {
                name,
                instance: Some(instance),
            }),
            _ => Err(denied("corral 身份不完整")),
        }
    }

    pub fn matches(&self, name: &str, instance: &str) -> bool {
        self.name == name && self.instance.as_deref() == Some(instance)
    }

    pub fn role(&self, r: &Room) -> Option<&'static str> {
        if self.instance.is_none() {
            Some("user")
        } else if self.name == r.opened_by && self.instance == r.opener_instance {
            Some("opener")
        } else {
            None
        }
    }

    pub fn room(&self) -> Option<&str> {
        self.name
            .strip_prefix("swarm/")?
            .split_once('/')
            .map(|(id, _)| id)
            .filter(|id| valid(id))
    }

    pub fn check(&self, root: &Path, read: Option<&Path>) -> Result<()> {
        if let Some(id) = self.room() {
            let dir = root.join(id);
            if dir.is_dir() {
                // During startup a participant may run before the roster is published.
                let room = read_state(&dir).map_err(|_| denied("本场尚未开好"))?;
                if room.group_count.is_some() {
                    return crate::grouped::check(&dir, self, read);
                }
                if room.build.is_some()
                    && (read != Some(dir.as_path()) || room.participant(self).is_none())
                {
                    return Err(denied("分工场成员只能查看本场和按分工干活"));
                }
                if room.participant(self).is_some() {
                    if read.is_none() {
                        return Err(denied("参加者不能开场、插话、追问、叫停或解散"));
                    }
                    if room.phase == Phase::FirstRound {
                        return Err(denied("第一轮还没说完，暂时不能看留言板"));
                    }
                    if read.is_some_and(is_grouped) {
                        return Err(denied("不能旁观分组讨论"));
                    }
                }
            }
        }
        Ok(())
    }
}

fn valid(id: &str) -> bool {
    id.split_once('-').is_some_and(|(day, n)| {
        day.len() == 6
            && day.bytes().all(|b| b.is_ascii_digit())
            && !n.is_empty()
            && n.bytes().all(|b| b.is_ascii_digit())
    })
}

pub(crate) fn create(root: &Path) -> Result<(String, PathBuf)> {
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(root)?;
    let day = local(now());
    for number in 1u64.. {
        let id = format!(
            "{:02}{:02}{:02}-{number}",
            day.tm_year % 100,
            day.tm_mon + 1,
            day.tm_mday
        );
        let dir = root.join(&id);
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => return Ok((id, dir)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    unreachable!()
}

pub(crate) fn lock(dir: &Path, name: &str) -> Result<File> {
    let f = File::options()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(dir.join(name))?;
    f.lock()?;
    Ok(f)
}

// All boards in one swarm share the stop / delivery boundary.
fn whole(dir: &Path) -> &Path {
    if dir.file_name().and_then(|s| s.to_str()).is_some_and(valid) {
        dir
    } else {
        dir.parent().unwrap()
    }
}

pub(crate) fn is_grouped(dir: &Path) -> bool {
    is_overview(whole(dir))
}

pub(crate) fn is_overview(dir: &Path) -> bool {
    dir.join("grouped.json").is_file()
}

pub(crate) fn write_lock(dir: &Path) -> Result<File> {
    lock(whole(dir), "write.lock")
}

pub(crate) fn postman(dir: &Path, r: &Room) -> Result<&'static str> {
    if r.done() && r.id.contains('/') {
        return Ok("exited");
    }
    // A group's second round can run in any round of the parent swarm.
    let lock = if r.id.contains('/') && !r.is_meeting() && !r.followups.is_empty() {
        read_state(whole(dir))?.current().lock_name()
    } else {
        r.current().lock_name()
    };
    let file = File::open(whole(dir).join(lock))?;
    match file.try_lock_shared() {
        Ok(()) if file.metadata()?.len() > 0 => Ok("exited"),
        Ok(()) => Ok("lost"),
        Err(TryLockError::WouldBlock) => Ok("running"),
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

// A worker may have failed because its directory became read-only. Keep
// its final state alongside grouped.json in that case, including on close.
fn failed_path(dir: &Path) -> PathBuf {
    dir.with_extension("failed.json")
}

fn state_path(dir: &Path) -> PathBuf {
    if dir.join(BUILD_STATE).is_file() {
        dir.join(BUILD_STATE)
    } else if is_overview(dir) {
        dir.join("grouped.json")
    } else if dir != whole(dir) && failed_path(dir).is_file() {
        failed_path(dir)
    } else {
        dir.join("state.json")
    }
}

pub(crate) fn read_state(dir: &Path) -> Result<Room> {
    let bytes = fs::read(state_path(dir))?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub(crate) fn list(root: &Path) -> Result<Vec<Room>> {
    let mut rooms = Vec::new();
    if root.exists() {
        for entry in fs::read_dir(root)? {
            let dir = entry?.path();
            if dir.file_name().and_then(|n| n.to_str()).is_some_and(valid)
                && state_path(&dir).is_file()
            {
                rooms.push(read_state(&dir)?);
            }
        }
    }
    rooms.sort_by(|a, b| b.first.started_at.total_cmp(&a.first.started_at));
    Ok(rooms)
}

pub(crate) fn valid_board(name: &str) -> bool {
    name == "top"
        || name
            .strip_prefix('g')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
}

pub(crate) fn resolve(root: &Path, id: Option<&str>) -> Result<PathBuf> {
    if let Some(id) = id {
        let dir = root.join(id);
        if valid(id) && state_path(&dir).is_file() {
            return Ok(dir);
        }
        if let Some((parent, board)) = id.split_once('/')
            && valid(parent)
            && valid_board(board)
            && is_grouped(&dir)
        {
            if dir.join("state.json").is_file() {
                return Ok(dir);
            }
            if board == "top" {
                return Err(denied("组长会尚未开始"));
            }
        }
        return Err(missing("找不到这一场"));
    }
    let mut open = list(root)?.into_iter().filter(|r| r.phase != Phase::Closed);
    let r = open
        .next()
        .ok_or_else(|| missing("没有未解散的场，请指定场号"))?;
    if open.next().is_some() {
        return Err(missing("有好几场没解散，请指定场号"));
    }
    Ok(root.join(r.id))
}

pub(crate) fn load(dir: &Path) -> Result<Room> {
    let mut r = read_state(dir)?;
    if r.board_bytes != 0 {
        let board = File::open(dir.join("board.jsonl"))?.take(r.board_bytes);
        r.messages = serde_json::Deserializer::from_reader(io::BufReader::new(board))
            .into_iter()
            .collect::<serde_json::Result<_>>()?;
    }
    Ok(r)
}

pub(crate) fn save(dir: &Path, r: &Room) -> Result<()> {
    let path = if r.build.is_some() {
        dir.join(BUILD_STATE)
    } else if r.group_count.is_some() {
        dir.join("grouped.json")
    } else {
        state_path(dir)
    };
    persist(&path, r)
}

pub(crate) fn fail_group(dir: &Path, r: &mut Room) -> Result<()> {
    if !r.done() {
        r.finish("failed");
    }
    save(dir, r).or_else(|_| persist(&failed_path(dir), r))
}

fn persist(path: &Path, r: &Room) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    tmp.write_all(&serde_json::to_vec(r)?)?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

pub(crate) fn append(dir: &Path, r: &mut Room, message: Message) -> Result<Value> {
    write_message(dir, r, message)?;
    save(dir, r)?;
    Ok(json!({"ok":true,"id":r.id,"n":r.messages.len()}))
}

pub(crate) fn write_message(dir: &Path, r: &mut Room, message: Message) -> Result<()> {
    let mut line = serde_json::to_vec(&message)?;
    line.push(b'\n');
    let mut board = File::options()
        .append(true)
        .create(true)
        .mode(0o600)
        .open(dir.join("board.jsonl"))?;
    // Discard only a tail never committed by an interrupted writer.
    if board.metadata()?.len() != r.board_bytes {
        board.set_len(r.board_bytes)?;
    }
    board.write_all(&line)?;
    r.board_bytes += line.len() as u64;
    r.messages.push(message);
    Ok(())
}
