//! A build shares the board, identities and postman lock with discussions.
//! Workers precede the leader in members. Only the CLI uses one-based numbers.
mod git;
mod mail;
mod plan;
mod run;

pub(crate) use plan::preview;
pub(crate) use run::open;

use crate::{
    Actor, Result,
    board::{self, Message, Phase, Room, awake, now},
    close_members, corral, denied, usage,
};
use State::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{io, path::Path};

#[derive(Serialize, Deserialize, Copy, Clone, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
enum State {
    Waiting,
    Working,
    Submitted,
    Collected,
    Stuck,
    Stopped,
    Failed,
}

#[derive(Serialize, Deserialize)]
struct Part {
    spec: plan::Spec,
    state: State,
    #[serde(default)]
    merged: bool,
    problem: Option<String>,
    returns: u8,
    worktree: Option<String>,
    branch: Option<String>,
    report: Option<String>,
    #[serde(flatten)]
    replies: Replies,
    reminded: bool,
}

impl Part {
    fn new(spec: plan::Spec) -> Self {
        Self {
            spec,
            state: Waiting,
            merged: false,
            problem: None,
            returns: 0,
            worktree: None,
            branch: None,
            report: None,
            replies: Replies::default(),
            reminded: false,
        }
    }

    fn set(&mut self, state: State, problem: Option<String>) {
        self.state = state;
        self.merged |= state == Collected;
        self.problem = problem;
        if !matches!(state, Working | Stuck) {
            self.replies = Replies::default();
            self.reminded = false;
        }
    }

    fn settled(&self) -> bool {
        matches!(self.state, Collected | Stopped | Failed)
    }

    fn prior_version(&self, n: usize) -> Option<String> {
        (self.merged && matches!(self.state, Stopped | Failed))
            .then(|| format!("第 {n} 份没改好，结果分支里是退回前的那版"))
    }

    fn problem(&self, n: usize) -> Option<String> {
        match (self.prior_version(n), &self.problem) {
            (Some(note), Some(reason)) => Some(format!("{note}。{reason}")),
            (note, _) => note.or_else(|| self.problem.clone()),
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Replies {
    waiting_for: Vec<String>,
    waiting_since: Option<f64>,
}

impl Replies {
    fn wait_for(&mut self, name: String) {
        if !self.waiting_for.contains(&name) {
            self.waiting_for.push(name);
            self.waiting_since.get_or_insert_with(awake);
        }
    }

    fn pending(&mut self, time: f64) -> bool {
        if self.waiting_since.is_some_and(|t| time - t >= 600.) {
            *self = Self::default();
        }
        !self.waiting_for.is_empty()
    }

    fn replied(&mut self, name: &str) -> bool {
        let before = self.waiting_for.len();
        self.waiting_for.retain(|id| id != name);
        if self.waiting_for.is_empty() {
            self.waiting_since = None;
        }
        self.waiting_for.len() != before
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Build {
    repo: String,
    branch: String,
    before: git::Snapshot,
    repo_changes: Vec<String>,
    parts: Vec<Part>,
    merging: Option<git::Merge>,
    reviews: Vec<usize>,
    #[serde(default)]
    leader_reminders: u8,
    #[serde(default)]
    leader_wait: Replies,
    inbox: Vec<mail::Inbox>,
}

impl Build {
    fn replies(&mut self, i: usize) -> &mut Replies {
        match self.parts.get_mut(i) {
            Some(p) => &mut p.replies,
            None => &mut self.leader_wait,
        }
    }

    fn dependencies(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        self.parts[i]
            .spec
            .after
            .iter()
            .map(|&n| n - 1)
            .filter(|&j| self.parts[j].state != Collected)
    }

    fn incomplete(&self, label: &str) -> String {
        let mut missing = Vec::new();
        let mut notes = Vec::new();
        for (i, p) in self.parts.iter().enumerate() {
            if let Some(note) = p.prior_version(i + 1) {
                notes.push(note);
            } else if p.state != Collected {
                missing.push((i + 1).to_string());
            }
        }
        if !missing.is_empty() {
            notes.push(format!("{label}：{}", missing.join("、")));
        }
        notes.join("。")
    }

    fn collected(&self) -> usize {
        self.parts.iter().filter(|p| p.state == Collected).count()
    }

    pub(crate) fn summary(&self, out: &mut Value) {
        out["mode"] = json!("build");
        out["repo"] = json!(self.repo);
        out["branch"] = json!(self.branch);
        out["parts"] = json!(self.parts.len());
        out["collected"] = json!(self.collected());
    }

    pub(crate) fn public(&self, r: &Room, out: &mut Value) {
        out["mode"] = json!("build");
        out["repo"] = json!(self.repo);
        out["branch"] = json!(self.branch);
        out["repo_changes"] = json!(self.repo_changes);
        out["questions"] = json!(r.questions);
        out["turns"] = Value::Null;
        for (i, m) in out["members"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            m["part"] = json!((i < self.parts.len()).then_some(i + 1));
        }
        out["parts"] = Value::Array(
            self.parts
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let waiting = if p.state == Waiting {
                        self.dependencies(i)
                            .map(|j| r.members[j].id.clone())
                            .collect()
                    } else {
                        p.replies.waiting_for.clone()
                    };
                    json!({
                        "n":i+1,"title":p.spec.title,"files":p.spec.files,"after":p.spec.after,
                        "member":r.members[i].id,"state":p.state,"problem":p.problem(i+1),"waiting_for":waiting,
                        "returns":p.returns,"worktree":p.worktree,"branch":p.branch,"report":p.report
                    })
                })
                .collect(),
        );
    }

    fn index(&self, n: usize) -> Result<usize> {
        if !(1..=self.parts.len()).contains(&n) {
            return Err(usage("没有这一份"));
        }
        Ok(n - 1)
    }

    fn part(&self, n: &str) -> Result<usize> {
        self.index(n.parse().map_err(|_| usage("请写份号"))?)
    }

    fn check_scopes(&self, reopening: Option<usize>) -> Result<()> {
        let active = |i: usize| !self.parts[i].settled() || reopening == Some(i);
        let waits = plan::check(
            &self.parts.iter().map(|p| &p.spec).collect::<Vec<_>>(),
            active,
        )?;
        if let Some(i) = reopening
            && let Some(j) = (0..self.parts.len()).find(|&j| active(j) && waits[j][i])
        {
            return Err(denied(&format!(
                "第 {} 份依赖第 {} 份，等第 {} 份结束后才能退回",
                j + 1,
                i + 1,
                j + 1
            )));
        }
        Ok(())
    }

    fn remove_review(&mut self, i: usize) {
        let first = self.reviews.first() == Some(&i);
        self.reviews.retain(|&j| i != j);
        if first {
            self.call_reviewer();
        }
    }

    fn review(&self, i: usize) -> Result<()> {
        if self.reviews.first() != Some(&i) {
            return Err(denied("请按交活顺序一次看一份"));
        }
        Ok(())
    }
}

impl Room {
    fn build(&self) -> &Build {
        self.build.as_ref().unwrap()
    }
    fn build_mut(&mut self) -> &mut Build {
        self.build.as_mut().unwrap()
    }

    fn leader_acted(&mut self) {
        self.build_mut().leader_reminders = 0;
        let leader = self.members.last_mut().unwrap();
        leader.idle_since = None;
        if leader.state == "stuck" {
            leader.state = "thinking".into();
            leader.problem = None;
        }
    }

    fn expired(&self) -> bool {
        awake() - self.started_tick >= f64::from(self.minutes) * 60.
    }

    fn writable_build(&mut self, dir: &Path) -> Result<()> {
        if self.done() {
            return Err(denied("本场已经结束"));
        }
        if board::postman(dir, self)? == "lost" {
            return Err(denied("邮差已经退出，请停场再解散"));
        }
        if self.expired() {
            // Let the postman close the writers. This command may itself be
            // running in the process tree of a writer that needs to be stopped.
            return Err(denied("已经到点"));
        }
        if self.build().merging.is_some() {
            return Err(denied("合并中断，请先停场"));
        }
        Ok(())
    }

    fn fail_part(&mut self, i: usize, why: String) {
        let note = format!("第 {} 份没成，{why}", i + 1);
        let b = self.build_mut();
        b.parts[i].set(Failed, Some(why));
        b.remove_review(i);
        b.leader_note(note.clone());
        b.opener_note(note);
    }

    fn progress(&mut self) {
        if !matches!(self.phase, Phase::Checking | Phase::Building) {
            return;
        }
        loop {
            let b = self.build_mut();
            let blocked = (0..b.parts.len()).find(|&i| {
                b.parts[i].state == Waiting
                    && b.dependencies(i)
                        .any(|j| matches!(b.parts[j].state, Failed | Stopped))
            });
            let Some(i) = blocked else {
                break;
            };
            b.parts[i].set(Stopped, Some("前置份没收进来".into()));
            self.members[i].problem("gone", "前置份没收进来");
        }
        if self.phase == Phase::Building && self.build().parts.iter().all(Part::settled) {
            let b = self.build_mut();
            b.inbox[b.parts.len()].push(mail::Letter::Finish);
            self.phase = Phase::Finishing;
        }
    }

    fn end_build(&mut self, dir: &Path, reason: &str) -> Result<()> {
        git::abort(self)?;
        self.elapsed = (awake() - self.started_tick) as u64;
        let mut stop = Vec::new();
        for (i, p) in self.build.as_mut().unwrap().parts.iter_mut().enumerate() {
            if !p.settled() {
                stop.push(self.members[i].clone());
                p.set(Stopped, None);
                self.members[i].problem("gone", "已停止");
            }
        }
        let stopped = stop_writers(self, &stop);
        let b = self.build_mut();
        if stopped.is_err() {
            b.opener_note("还有成员未能关掉，请解散时重试。".into());
        }
        match b.before.extra(&b.repo) {
            Ok(paths) => b.repo_changes = paths,
            Err(_) => b.opener_note("未能核对主仓库工作区，请检查。".into()),
        }
        self.finish(reason);
        board::save(dir, self)?;
        if matches!(reason, "timeout" | "failed") {
            Ok(())
        } else {
            stopped
        }
    }

    fn back(&mut self, i: usize, why: &str) {
        if self.members[i].state == "gone" {
            self.fail_part(i, format!("需要返工但原成员已退出，{why}"));
            return;
        }
        if self.build().parts[i].returns >= 2 {
            self.fail_part(i, format!("已退回两次，{why}"));
            return;
        }
        self.phase = Phase::Building;
        self.members[i].idle_since = None;
        let b = self.build_mut();
        b.remove_review(i);
        let p = &mut b.parts[i];
        p.returns += 1;
        p.set(Working, None);
        p.report = None;
        b.inbox[i].push(mail::Letter::Return(p.returns, why.into()));
    }
}

fn stop_writers(r: &mut Room, workers: &[crate::Member]) -> Result<()> {
    let (_, failed) = corral::close(workers);
    if !failed.is_empty() {
        for m in &mut r.members {
            if failed.contains(&m.agent) {
                m.problem("needs_you", "未能关掉，请检查或解散时重试");
            }
        }
        return Err(crate::Error::new(
            1,
            "stop_failed",
            &format!("未能关掉 {}", failed.join("、")),
        ));
    }
    Ok(())
}

fn save(dir: &Path, r: &mut Room) -> Result<Value> {
    r.progress();
    board::save(dir, r)?;
    Ok(json!({"ok":true,"id":r.id}))
}

pub(crate) fn participant(dir: &Path, who: &Actor, args: &[&str]) -> Result<Value> {
    let input = match args {
        ["done" | "say", "-"] | ["conclude"] => io::read_to_string(io::stdin())?,
        ["done" | "say", text] => text.to_string(),
        _ => String::new(),
    };
    let _lock = board::write_lock(dir)?;
    let mut r = board::load(dir)?;
    let i = r.participant(who).ok_or_else(|| denied("不是本场成员"))?;
    r.writable_build(dir)?;
    let leader = r.members[i].is_leader();
    // Rejected commands discard this snapshot. Only take persists an
    // intermediate state, so reset its counter after the merge attempt.
    if leader && args[0] != "take" {
        r.leader_acted();
    }
    if !leader && matches!(r.build().parts[i].state, Stopped | Failed) {
        return Err(denied("这一份已停止或没成"));
    }
    match args {
        ["say", _] => return mail::say(dir, &mut r, i, input.trim()),
        ["done", _] if !leader => {
            if input.trim().is_empty() {
                return Err(denied("请写做了什么、验证了什么、没做什么"));
            }
            if !matches!(r.build().parts[i].state, Working | Stuck) {
                return Err(denied("只能交正在做的那一份"));
            }
            git::verify(&r, i)?;
            let b = r.build_mut();
            b.parts[i].set(Submitted, None);
            b.parts[i].report = Some(input);
            b.reviews.push(i);
            if b.reviews.len() == 1 {
                b.call_reviewer();
            }
        }
        _ if !leader => return Err(denied("只能由组长操作")),
        ["ready"] if r.phase == Phase::Checking => r.phase = Phase::Building,
        ["ready"] => return Err(denied("已经开工")),
        ["files", n, files @ ..] => {
            let j = r.build().part(n)?;
            let b = r.build_mut();
            if b.parts[j].settled() {
                return Err(denied("这一份已结束"));
            }
            b.parts[j].spec.files = files.iter().map(|s| s.to_string()).collect();
            b.check_scopes(None)?;
            if b.parts[j].state != Waiting {
                b.parts[j].replies.replied(board::LEADER);
                b.inbox[j].note(format!("你的文件范围已改为 {}", files.join("、")));
            }
        }
        ["take", n] => {
            let j = r.build().part(n)?;
            r.build().review(j)?;
            let conflict = git::merge(dir, &mut r, j)?;
            r.leader_acted();
            if let Some(why) = conflict {
                r.back(j, &why);
                let mut result = save(dir, &mut r)?;
                result["message"] = json!(why);
                result["state"] = json!(r.build().parts[j].state);
                return Ok(result);
            }
            let b = r.build_mut();
            b.parts[j].set(Collected, None);
            b.remove_review(j);
        }
        ["back", n, why] if !why.trim().is_empty() => {
            let j = r.build().part(n)?;
            if r.build().parts[j].state == Collected {
                r.build().check_scopes(Some(j))?;
            } else {
                r.build().review(j)?;
            }
            r.back(j, why);
        }
        ["consult", question] => return mail::consult(dir, &mut r, question.trim()),
        ["halt", why] if !why.trim().is_empty() => {
            let msg = Message {
                n: r.messages.len() + 1,
                from: board::LEADER.into(),
                role: "leader".into(),
                at: now(),
                text: why.to_string(),
            };
            board::write_message(dir, &mut r, msg)?;
            r.end_build(dir, "halted")?;
        }
        ["conclude"] => {
            if r.phase != Phase::Finishing {
                return Err(denied("请等各份结束，做完检查再交结论"));
            }
            let mut lines = input.lines().map(str::trim);
            if input.chars().count() > 3000
                || ![
                    "## 做成了什么",
                    "## 怎么验证的",
                    "## 没做的和拿主意的",
                    "## 各份",
                ]
                .iter()
                .all(|title| lines.any(|line| line == *title))
            {
                return Err(denied(
                    "结论最多 3000 字，请按顺序写齐做成了什么、怎么验证的、没做的和拿主意的、各份四节",
                ));
            }
            let missing = r.build().incomplete("未收进来的份");
            r.first.conclusion = Some(if missing.is_empty() {
                input
            } else {
                format!("{missing}\n{input}")
            });
            r.end_build(dir, "done")?;
        }
        _ => return Err(usage(crate::USAGE)),
    }
    save(dir, &mut r)
}

pub(crate) fn manage(
    dir: &Path,
    who: &Actor,
    op: &str,
    n: Option<usize>,
    text: &str,
) -> Result<Value> {
    let lock = board::write_lock(dir)?;
    let mut r = board::load(dir)?;
    let role = who
        .role(&r)
        .ok_or_else(|| denied("只有用户和开场者能管理分工场"))?;
    if r.phase == Phase::Closed {
        return Err(denied("本场已解散，只能查看"));
    }
    if op == "close" {
        if !r.done() {
            return Err(denied("请先 stop 再解散"));
        }
        let mut result = close_members(&r.id, &r.members)?;
        let mut kept = Vec::new();
        let b = r.build.as_mut().unwrap();
        for (i, p) in b.parts.iter_mut().enumerate() {
            let error = git::remove(&r.cwd, &b.branch, p).err();
            if p.worktree.is_some() || p.branch.is_some() {
                let mut item = json!({"n":i+1,"worktree":p.worktree,"branch":p.branch});
                if let Some(e) = error {
                    item["message"] = e.value["message"].clone();
                }
                kept.push(item);
            }
        }
        result["kept"] = json!(kept);
        r.phase = Phase::Closed;
        board::save(dir, &r)?;
        return Ok(result);
    }
    if r.done() {
        return Err(denied("本场已经结束"));
    }
    let target = n.map(|n| r.build().index(n)).transpose()?;
    if op == "stop" && target.is_none() {
        let lost = board::postman(dir, &r)? == "lost";
        r.end_build(dir, "stopped")?;
        drop(lock);
        if lost && role == "opener" {
            // The opener cannot become idle for corral send until stop returns.
            return Ok(json!({"ok":true,"id":r.id,"message":mail::summary(&r)}));
        } else if lost {
            mail::notify(&r);
        }
        return Ok(json!({"ok":true,"id":r.id}));
    }
    r.writable_build(dir)?;
    if op == "tell" {
        return mail::tell(dir, &mut r, who, role, target, text);
    }
    let i = target.unwrap();
    if r.build().parts[i].settled() {
        return Err(denied("这一份已结束"));
    }
    let b = r.build_mut();
    b.parts[i].set(Stopped, None);
    b.remove_review(i);
    let member = r.members[i].clone();
    r.members[i].problem("gone", "已停止");
    let stopped = stop_writers(&mut r, &[member]);
    let response = save(dir, &mut r)?;
    stopped.map(|()| response)
}

pub(crate) fn answer(dir: &Path, who: &Actor, n: usize, text: &str) -> Result<Value> {
    let _lock = board::write_lock(dir)?;
    let mut r = board::load(dir)?;
    r.writable_build(dir)?;
    let role = who
        .role(&r)
        .ok_or_else(|| denied("只有用户和原开场者能回答"))?;
    let q = r
        .questions
        .get_mut(n - 1)
        .ok_or_else(|| denied("没有这个问题"))?;
    if q.answer.is_some() {
        return Err(denied("这个问题已经答过"));
    }
    q.answer = Some(text.into());
    q.answered_by = Some(who.name.clone());
    q.answered_at = Some(now());
    q.state = "answered".into();
    r.build_mut()
        .leader_note(format!("{} 回答第 {n} 问：{text}", who.name));
    crate::post(dir, &mut r, who.name.clone(), role, text)
}
