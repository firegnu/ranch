//! A build shares the board, identities and postman lock with discussions.
//! The leader is always member 0. After approval both lists are append-only.
mod files;
mod git;
mod mail;
mod plan;
mod run;

pub(crate) use mail::summary;
pub(crate) use plan::decide;
pub(crate) const AGENTS: usize = 4;
pub(crate) const MINUTES: u32 = 60;
pub(crate) use run::{open, stop_lost};

use crate::{
    Actor, Result,
    board::{self, Message, Phase, Room, awake, now},
    close_members, corral, denied, postman, usage,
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
    Dropped,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RunResult {
    Collected,
    Returned,
    Conflict,
    Dropped,
    Left,
    Stopped,
}

#[derive(Serialize, Deserialize)]
struct Run {
    member: String,
    started_at: f64,
    submitted_at: Option<f64>,
    ended_at: Option<f64>,
    result: Option<RunResult>,
}

#[derive(Serialize, Deserialize)]
struct Part {
    spec: plan::Spec,
    state: State,
    #[serde(default)]
    runs: Vec<Run>,
    added_at: Option<String>,
    submissions: usize,
    problem: Option<String>,
    returns: u8,
    branch: Option<String>,
    report: Option<String>,
    #[serde(flatten)]
    replies: Replies,
    #[serde(default)]
    files: files::Files,
    #[serde(default)]
    file_wait: std::collections::BTreeMap<usize, files::Files>,
    reminded: bool,
}

impl Part {
    fn new(spec: plan::Spec, added_at: Option<String>) -> Self {
        Self {
            spec,
            state: Waiting,
            runs: vec![],
            added_at,
            submissions: 0,
            problem: None,
            returns: 0,
            branch: None,
            report: None,
            replies: Replies::default(),
            files: Default::default(),
            file_wait: Default::default(),
            reminded: false,
        }
    }

    fn start_run(&mut self, at: f64) {
        self.runs.push(Run {
            member: self.spec.member.clone().unwrap(),
            started_at: at,
            submitted_at: None,
            ended_at: None,
            result: None,
        });
    }

    fn end_run(&mut self, result: RunResult, at: f64) {
        if let Some(run) = self.runs.last_mut().filter(|r| r.ended_at.is_none()) {
            run.ended_at = Some(at);
            run.result = Some(result);
        }
    }

    fn set(&mut self, state: State, problem: Option<String>) {
        match state {
            Working if self.state == Waiting => self.start_run(now()),
            Submitted => {
                if let Some(run) = self.runs.last_mut() {
                    run.submitted_at = Some(now());
                }
            }
            Collected => self.end_run(RunResult::Collected, now()),
            Dropped => self.end_run(RunResult::Dropped, now()),
            Stopped => self.end_run(RunResult::Stopped, now()),
            // A return can lead to either Working or Waiting. back records both cases.
            Working | Waiting | Stuck => {}
        }
        self.state = state;
        self.problem = problem;
        if !matches!(state, Working | Stuck) {
            self.replies = Replies::default();
            self.file_wait.clear();
            self.reminded = false;
        }
    }

    fn settled(&self) -> bool {
        matches!(self.state, Collected | Stopped | Dropped)
    }

    fn assigned(&self, id: &str) -> bool {
        self.spec.member.as_deref() == Some(id)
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
    agents: usize,
    last_ask: usize,
    ask: Option<plan::Ask>,
    warned: bool,
    parts: Vec<Part>,
    branches: Vec<git::Branch>,
    merging: Option<git::Merge>,
    reviews: Vec<usize>,
    leader_reminders: u8,
    leader_wait: Replies,
    inbox: Vec<mail::Inbox>,
    opener: mail::Inbox,
}

impl Build {
    fn ready(&self, p: &Part) -> bool {
        p.state == Waiting
            && p.spec
                .after
                .iter()
                .all(|&n| self.parts[n - 1].state == Collected)
    }

    fn incomplete(&self, label: &str) -> String {
        let missing = self
            .parts
            .iter()
            .enumerate()
            .filter(|(_, p)| p.state != Collected)
            .map(|(i, _)| (i + 1).to_string())
            .collect::<Vec<_>>();
        if missing.is_empty() {
            String::new()
        } else {
            format!("{label}：{}", missing.join("、"))
        }
    }

    fn collected(&self) -> usize {
        self.parts.iter().filter(|p| p.state == Collected).count()
    }

    fn common(&self, r: &Room, out: &mut Value) {
        out["mode"] = json!("build");
        out["repo"] = json!(self.repo);
        out["branch"] = json!(self.branch);
        out["agents"] = json!(self.agents);
        out["agents_now"] = json!(if r.phase == Phase::Planning {
            0
        } else {
            r.writer_count()
        });
        out["ask"] = json!(self.ask);
    }

    pub(crate) fn summary(&self, r: &Room, out: &mut Value) {
        self.common(r, out);
        out["parts"] = json!(self.parts.iter().filter(|p| p.state != Dropped).count());
        out["collected"] = json!(self.collected());
    }

    pub(crate) fn public(&self, r: &Room, out: &mut Value) {
        self.common(r, out);
        out["repo_changes"] = json!(self.repo_changes);
        out["questions"] = json!(r.questions);
        out["turns"] = Value::Null;
        for (i, m) in out["members"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            m["part"] = json!(r.current_part(i).map(|j| j + 1));
            m["worktree"] = json!(r.members[i].worktree);
        }
        out["parts"] = Value::Array(self.parts.iter().enumerate().map(|(i,p)|json!({
            "n":i+1,"title":p.spec.title,"detail":p.spec.detail,"files":p.files,"files_hint":p.spec.files_hint,
            "after":p.spec.after,"added_at":p.added_at,"member":p.spec.member,"state":p.state,
            "problem":p.problem,"waiting_for":self.waiting_for(p),
            "returns":p.returns,"branch":p.branch,"report":p.report,"runs":p.runs
        })).collect());
    }

    fn part(&self, n: &str) -> Result<usize> {
        n.parse::<usize>()
            .ok()
            .filter(|n| (1..=self.parts.len()).contains(n))
            .map(|n| n - 1)
            .ok_or_else(|| usage("请写已有的件号"))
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

    fn writer_count(&self) -> usize {
        self.members.iter().skip(1).filter(|m| m.active()).count()
    }

    fn writer(&self, id: &str) -> Result<usize> {
        self.members
            .iter()
            .position(|m| m.id == id && !m.is_leader() && m.active())
            .ok_or_else(|| denied(&format!("名单里没有 {id} 或该成员已离开")))
    }

    fn current_part(&self, i: usize) -> Option<usize> {
        if !self.members[i].active() {
            return None;
        }
        self.build().parts.iter().position(|p| {
            p.assigned(&self.members[i].id) && matches!(p.state, Working | Submitted | Stuck)
        })
    }

    fn working_part(&self, i: usize) -> Result<usize> {
        let j = self.current_part(i).ok_or_else(|| denied("手上没有活"))?;
        if !matches!(self.build().parts[j].state, Working | Stuck) {
            return Err(denied("只能操作正在做的那一份"));
        }
        Ok(j)
    }

    fn log(&mut self, dir: &Path, from: &str, role: &str, text: String) -> Result<()> {
        let msg = Message {
            n: self.messages.len() + 1,
            from: from.into(),
            role: role.into(),
            at: now(),
            text,
        };
        board::write_message(dir, self, msg)
    }

    fn leader_log(&mut self, dir: &Path, text: String) -> Result<()> {
        self.log(dir, board::LEADER, "leader", text)
    }

    fn leader_acted(&mut self) {
        self.build_mut().leader_reminders = 0;
        let leader = &mut self.members[0];
        leader.idle_since = None;
        if leader.state == "stuck" {
            leader.state = "thinking".into();
            leader.problem = None;
        }
    }

    fn build_seconds(&self) -> f64 {
        if self.phase == Phase::Planning {
            0.
        } else {
            awake() - self.started_tick
        }
    }

    fn expired(&self) -> bool {
        self.build_seconds() >= f64::from(self.minutes) * 60.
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

    fn release(&mut self, j: usize, why: &str, result: RunResult) {
        self.free_files(j, None);
        let location = self.previous(j).unwrap_or_default();
        let reason = format!("{why}。{location}请重新安排");
        let b = self.build_mut();
        b.remove_review(j);
        let p = &mut b.parts[j];
        p.end_run(result, now());
        p.set(Waiting, Some(reason.clone()));
        p.spec.member = None;
        p.branch = None;
        p.report = None;
        p.returns = 0;
        b.leader_note(format!("第 {} 件{reason}", j + 1));
    }

    fn previous(&self, j: usize) -> Option<String> {
        let mut locations = String::new();
        for old in self.build().branches.iter().filter(|b| b.n == j + 1) {
            let path = self.members[old.member].worktree.as_deref()?;
            locations.push_str(&format!("旧分支 {}，旧目录 {path}。", old.name));
        }
        (!locations.is_empty()).then_some(locations)
    }

    fn leave(&mut self, i: usize, dismissed: bool, why: &str) {
        let id = self.members[i].id.clone();
        self.members[i].problem(if dismissed { "dismissed" } else { "gone" }, why);
        self.build_mut().leader_wait.replied(&id);
        for j in 0..self.build().parts.len() {
            let p = &mut self.build_mut().parts[j];
            p.replies.replied(&id);
            if p.assigned(&id) && !p.settled() && (dismissed || p.state != Submitted) {
                self.release(j, &format!("{id} {why}"), RunResult::Left);
            }
        }
    }

    fn dismiss(&mut self, i: usize, why: &str) -> Result<()> {
        if self.phase == Phase::Planning {
            return Err(denied("请先等用户同意分法"));
        }
        let member = self.members[i].clone();
        stop_members(self, &[member])?;
        self.leave(i, true, why);
        Ok(())
    }

    fn progress(&mut self) {
        if self.phase == Phase::Building && self.build().parts.iter().all(Part::settled) {
            self.build_mut().inbox[0].push(mail::Letter::Finish);
            self.phase = Phase::Finishing;
        }
    }

    fn end_build(&mut self, dir: &Path, reason: &str, direct_reply: bool) -> Result<()> {
        git::abort(self)?;
        self.elapsed = self.build_seconds() as u64;
        self.build_mut().ask = None;
        for p in &mut self.build_mut().parts {
            if !p.settled() {
                let problem = p.problem.take();
                p.set(Stopped, problem);
                p.files.clear();
            }
        }
        // A leader running halt or conclude must be allowed to return.
        let stopped = if reason == "done" {
            Ok(())
        } else {
            let first = usize::from(reason == "halted");
            let stop = self.members[first..]
                .iter()
                .filter(|m| m.active())
                .cloned()
                .collect::<Vec<_>>();
            let result = stop_members(self, &stop);
            if result.is_ok() {
                for m in &mut self.members[first..] {
                    if m.active() {
                        m.problem("gone", "已停止");
                    }
                }
            }
            result
        };
        let b = self.build_mut();
        if stopped.is_err() {
            b.opener_note("还有成员未能关掉，请解散时重试。".into());
        }
        match b.before.extra(&b.repo) {
            Ok(paths) => b.repo_changes = paths,
            Err(_) => b.opener_note("未能核对主仓库工作区，请检查。".into()),
        }
        self.finish(reason);
        if direct_reply && stopped.is_ok() {
            self.notices.insert(1, board::Notice::Sent { at: now() });
        }
        board::save(dir, self)?;
        if matches!(reason, "timeout" | "failed") {
            Ok(())
        } else {
            stopped
        }
    }

    fn back(&mut self, j: usize, why: &str, conflict: bool) -> Result<()> {
        let p = &self.build().parts[j];
        let result = if conflict {
            RunResult::Conflict
        } else {
            RunResult::Returned
        };
        let Ok(i) = self.writer(p.spec.member.as_deref().unwrap()) else {
            self.release(j, &format!("原成员已退出，{why}"), result);
            return Ok(());
        };
        if !conflict && p.returns >= 2 {
            return Err(denied("已经退回两次，请换人或放弃"));
        }
        self.members[i].idle_since = None;
        let b = self.build_mut();
        b.remove_review(j);
        let p = &mut b.parts[j];
        p.returns += u8::from(!conflict);
        let at = now();
        p.end_run(result, at);
        p.start_run(at);
        p.set(Working, None);
        p.report = None;
        b.inbox[i].push(mail::Letter::Return(j, p.submissions, why.into()));
        Ok(())
    }
}

fn stop_members(r: &mut Room, workers: &[crate::Member]) -> Result<()> {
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
        ["done" | "say" | "split" | "add", "-"] | ["conclude"] => io::read_to_string(io::stdin())?,
        ["done" | "say", text] => text.to_string(),
        _ => String::new(),
    };
    let _lock = board::write_lock(dir)?;
    let mut r = board::load(dir)?;
    let i = r.participant(who).ok_or_else(|| denied("不是本场成员"))?;
    r.writable_build(dir)?;
    let leader = r.members[i].is_leader();
    // Only take can persist an intermediate state for the leader.
    if leader && args[0] != "take" {
        r.leader_acted();
    }
    if !r.members[i].active() {
        return Err(denied("该成员已离开"));
    }
    match args {
        ["say", _] => return mail::say(dir, &mut r, i, input.trim()),
        ["claim" | "release", paths @ ..] => {
            if leader {
                return Err(denied("只有写的人能登记或放开文件"));
            }
            let j = r.working_part(i)?;
            r.change_files(dir, j, paths, args[0] == "release")?;
        }
        ["done", _] if !leader => {
            if input.trim().is_empty() {
                return Err(denied("请写做了什么、验证了什么、没做什么"));
            }
            let j = r.working_part(i)?;
            let (base, tip) = git::verify(&r, j)?;
            let paths = git::changed(&r.cwd, &base, &tip)?;
            r.claim(dir, j, paths, true)?;
            let b = r.build_mut();
            b.parts[j].set(Submitted, None);
            b.parts[j].submissions += 1;
            b.parts[j].report = Some(input);
            b.reviews.push(j);
            if b.reviews.len() == 1 {
                b.call_reviewer();
            }
        }
        _ if !leader => return Err(denied("只能由组长操作")),
        ["split" | "add", "-"] => r.propose(dir, args[0] == "split", &input)?,
        ["request", flags @ .., why] if !why.trim().is_empty() => r.request(flags, why)?,
        ["give" | "drop" | "dismiss", ..] if r.phase == Phase::Planning => {
            return Err(denied("请等用户同意分法"));
        }
        ["give", n, id, why] if !why.trim().is_empty() => {
            let j = r.build().part(n)?;
            r.writer(id)?;
            let p = &mut r.build_mut().parts[j];
            if p.state != Waiting {
                return Err(denied("只能派还没开始的活"));
            }
            p.spec.member = Some(id.to_string());
            p.problem = None;
            r.leader_log(dir, format!("把第 {n} 件派给 {id}，{why}"))?;
        }
        ["drop", n, why] if !why.trim().is_empty() => {
            let j = r.build().part(n)?;
            let b = r.build();
            if b.parts[j].settled() {
                return Err(denied("这一件已结束"));
            }
            if let Some(k) = b
                .parts
                .iter()
                .position(|p| !p.settled() && p.spec.after.contains(&(j + 1)))
            {
                return Err(denied(&format!("请先放弃第 {} 件", k + 1)));
            }
            if let Some(id) = &b.parts[j].spec.member
                && let Ok(i) = r.writer(id)
                && r.current_part(i) == Some(j)
            {
                r.build_mut().inbox[i].note(format!(
                    "第 {n} 件已放弃，{why}。请停止这件活，有改动先提交到旧分支。"
                ));
            }
            r.free_files(j, None);
            r.build_mut().parts[j].set(Dropped, None);
            r.build_mut().remove_review(j);
            r.leader_log(dir, format!("放弃第 {n} 件，{why}"))?;
        }
        ["dismiss", id, why] if !why.trim().is_empty() => {
            let i = r.writer(id)?;
            r.dismiss(i, why)?;
            r.leader_log(dir, format!("请走 {id}，{why}"))?;
        }
        ["take", n] => {
            let j = r.build().part(n)?;
            r.build().review(j)?;
            let conflict = git::merge(dir, &mut r, j)?;
            r.leader_acted();
            if let Some(why) = conflict {
                r.back(j, &why, true)?;
                let mut result = save(dir, &mut r)?;
                result["message"] = json!(why);
                result["state"] = json!(r.build().parts[j].state);
                return Ok(result);
            }
            r.free_files(j, None);
            let b = r.build_mut();
            b.parts[j].set(Collected, None);
            b.remove_review(j);
        }
        ["back", n, why] if !why.trim().is_empty() => {
            let j = r.build().part(n)?;
            r.build().review(j)?;
            r.back(j, why, false)?;
        }
        ["consult", question] => return mail::consult(dir, &mut r, question.trim()),
        ["halt", why] if !why.trim().is_empty() => {
            r.leader_log(dir, why.to_string())?;
            r.end_build(dir, "halted", false)?;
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
            r.end_build(dir, "done", false)?;
        }
        _ => return Err(usage(crate::USAGE)),
    }
    save(dir, &mut r)
}

pub(crate) fn manage(
    dir: &Path,
    who: &Actor,
    op: &str,
    name: Option<&str>,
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
        for m in &mut r.members {
            if m.active() {
                m.problem("gone", "已解散");
            }
        }
        result["kept"] = git::cleanup(&mut r);
        r.phase = Phase::Closed;
        board::save(dir, &r)?;
        return Ok(result);
    }
    if r.done() {
        return Err(denied("本场已经结束"));
    }
    if op == "stop" && name.is_none() {
        let lost = board::postman(dir, &r)? == "lost";
        if lost && role == "user" && r.opener_instance.is_some() {
            drop(lock);
            return postman::launch("__stop_build", &[&r.id]);
        }
        let direct_reply = lost && role == "opener";
        r.end_build(dir, "stopped", direct_reply)?;
        if direct_reply {
            // The opener cannot become idle for corral send until stop returns.
            return Ok(json!({"ok":true,"id":r.id,"message":mail::summary(&r)}));
        }
        return Ok(json!({"ok":true,"id":r.id}));
    }
    r.writable_build(dir)?;
    let target = name
        .map(|id| {
            if id == board::LEADER && op == "tell" {
                Ok(0)
            } else {
                r.writer(id)
            }
        })
        .transpose()?;
    if op == "tell" {
        return mail::tell(dir, &mut r, who, role, target, text);
    }
    let i = target.unwrap();
    r.dismiss(i, "被单独停掉")?;
    r.log(
        dir,
        &who.name,
        role,
        format!("单独停止 {}", r.members[i].id),
    )?;
    save(dir, &mut r)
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
