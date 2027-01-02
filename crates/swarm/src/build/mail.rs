use super::{Build, State::*};
use crate::{
    Actor, Result,
    board::{self, Phase, Question, Room, awake, now},
    corral::{self, Observation, Status},
    denied, postman,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::VecDeque, path::Path, process::Child};

#[derive(Serialize, Deserialize)]
pub(super) enum Letter {
    Note(String),
    Job(usize, usize, String),
    Blocked(usize),
    Time(u32),
    Return(usize, usize, String),
    Review(usize, usize),
    Finish,
    Reminder(usize),
    LeaderReminder,
    Question(usize),
}

#[derive(Serialize, Deserialize, Default)]
pub(super) struct Inbox {
    letters: VecDeque<Letter>,
    retry_at: f64,
    idle_only: bool,
}

impl Inbox {
    pub fn is_empty(&self) -> bool {
        self.letters.is_empty()
    }

    pub fn note(&mut self, text: String) {
        self.push(Letter::Note(text));
    }
    pub fn push(&mut self, letter: Letter) {
        self.letters.push_back(letter);
    }
}

impl Build {
    pub fn has_opener_mail(&self) -> bool {
        !self.opener.is_empty()
    }
    pub fn leader_note(&mut self, text: String) {
        self.inbox[0].note(text);
    }
    pub fn opener_note(&mut self, text: String) {
        self.opener.note(text);
    }
    pub fn call_reviewer(&mut self) {
        if let Some(&i) = self.reviews.first() {
            self.inbox[0].push(Letter::Review(i, self.parts[i].submissions));
        }
    }
}

impl Room {
    fn replies(&mut self, i: usize) -> Option<&mut super::Replies> {
        if i == 0 {
            return Some(&mut self.build_mut().leader_wait);
        }
        let j = self.current_part(i)?;
        Some(&mut self.build_mut().parts[j].replies)
    }
}

fn mentions(r: &Room, text: &str) -> Vec<usize> {
    r.members
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            if m.is_leader() {
                text.contains("@组长")
            } else {
                postman::mentions(text, &m.id)
            }
        })
        .map(|(i, _)| i)
        .collect()
}

fn relay(r: &mut Room, targets: &[usize], from: &str, text: &str) {
    let n = r.messages.len() + 1;
    for &j in targets {
        r.build_mut().inbox[j].note(format!("留言 #{n} {from}  {text}"));
    }
}

pub(super) fn say(dir: &Path, r: &mut Room, i: usize, text: &str) -> Result<Value> {
    if text.is_empty() || text.chars().count() > 300 {
        return Err(denied("每条留言应为 1 到 300 字"));
    }
    let from = r.members[i].id.clone();
    let role = r.members[i].role();
    let mut targets = mentions(r, text);
    targets.retain(|&j| j != i);
    for &j in &targets {
        let name = r.members[j].id.clone();
        if !r.replies(j).is_some_and(|replies| replies.replied(&from))
            && r.members[j].active()
            && !r.members[j].instance.is_empty()
            && let Some(replies) = r.replies(i)
        {
            replies.wait_for(name);
        }
    }
    relay(r, &targets, &from, text);
    crate::post(dir, r, from, role, text)
}

pub(super) fn tell(
    dir: &Path,
    r: &mut Room,
    who: &Actor,
    role: &str,
    target: Option<usize>,
    text: &str,
) -> Result<Value> {
    let mut targets = if let Some(j) = target {
        vec![j]
    } else {
        mentions(r, text)
    };
    if targets.is_empty() {
        targets.push(0);
    }
    let from = if role == "user" {
        "用户".to_owned()
    } else {
        format!("开场者 {}", who.name)
    };
    relay(r, &targets, &from, text);
    crate::post(dir, r, who.name.clone(), role, text)
}

pub(super) fn consult(dir: &Path, r: &mut Room, text: &str) -> Result<Value> {
    if text.is_empty() || text.chars().count() > 300 {
        return Err(denied("问题应为 1 到 300 字"));
    }
    if r.questions.len() >= 3 {
        return Err(denied("整场最多往上问三个问题"));
    }
    let n = r.questions.len() + 1;
    let to = r.opener_instance.as_ref().map(|_| r.opened_by.clone());
    if to.is_some() {
        r.build_mut().opener.push(Letter::Question(n));
    }
    r.questions.push(Question {
        n,
        text: text.into(),
        to,
        state: "waiting".into(),
        asked_at: now(),
        expires_at: None,
        answer: None,
        answered_by: None,
        answered_at: None,
    });
    crate::post(dir, r, board::LEADER.into(), "leader", text)
}

fn building_reminder(r: &Room) -> Option<String> {
    let b = r.build();
    // Recent input never counted as busy for the leader's reminders.
    let busy: Vec<_> = r
        .members
        .iter()
        .filter(|m| m.state == "thinking" && !m.recent_input)
        .map(|m| m.id.as_str())
        .collect();
    let mut notes = Vec::new();
    if let Some(&i) = b.reviews.first() {
        notes.push(Letter::Review(i, b.parts[i].submissions).text(r, Some(0))?);
    }
    if let Some(cycle) = b.file_cycle(&busy) {
        notes.push(cycle);
    }
    for (j, p) in b.parts.iter().enumerate() {
        if p.state == Stuck {
            notes.push(format!(
                "第 {} 件卡住了，{}。请处理。",
                j + 1,
                p.problem.as_deref().unwrap()
            ));
        }
    }
    let waiting = b.parts.iter().enumerate().find_map(|(j, p)| {
        if let Some(id) = &p.spec.member {
            let why = p.problem.as_deref()?;
            (p.state == Waiting && !busy.contains(&id.as_str()))
                .then(|| format!("第 {} 件交给了 {id}，暂时不能开工，{why}。请处理。", j + 1))
        } else {
            (b.ask.is_none() && b.ready(p)).then(|| {
                format!(
                    "第 {} 件还没人做，请用 ranch swarm give 指派，或用 drop 放弃。",
                    j + 1
                )
            })
        }
    });
    notes.extend(waiting);
    (!notes.is_empty()).then(|| notes.join("\n"))
}

impl Letter {
    // A member can have finished this job before the letter gets through.
    fn text(&self, r: &Room, to: Option<usize>) -> Option<String> {
        let b = r.build();
        match self {
            Self::Note(s) => Some(s.clone()),
            Self::Time(minutes) if *minutes >= r.minutes => {
                Some("剩余时间不超过 10 分钟，需要加时请用 ranch swarm request --minutes <总数> '理由'。".into())
            }
            Self::Job(j, attempt, text)
                if b.parts[*j].state == Working && b.parts[*j].submissions == *attempt => {
                Some(text.clone())
            }
            Self::Blocked(j) if b.parts[*j].state == Waiting
                && to.is_some_and(|i| b.parts[*j].assigned(&r.members[i].id)) => {
                let why = b.parts[*j].problem.as_deref()?;
                Some(format!("{why}。如有未提交改动，请先提交到旧分支，程序会再试。"))
            }
            Self::Return(j, attempt, why)
                if b.parts[*j].state == Working && b.parts[*j].submissions == *attempt => {
                Some(format!("第 {} 份退回：{why}。修改并提交后请用 ranch swarm done '说明' 或 ranch swarm done - 重新交活。", j + 1))
            }
            Self::Review(i, attempt)
                if b.reviews.first() == Some(i) && b.parts[*i].submissions == *attempt => {
                let n = i + 1;
                Some(format!(
                    "第 {n} 份已交，请用 ranch swarm show {} 看说明和分支，一次看一份。看完用 ranch swarm take {n} 或 ranch swarm back {n} '原因'。",
                    r.id
                ))
            }
            Self::Finish if r.phase == Phase::Finishing => {
                Some("能收的都已收齐，请按任务在结果 worktree 统一检查。有问题用 ranch swarm add - 增加修正，检查完用 ranch swarm conclude 交四节结论。".into())
            }
            Self::LeaderReminder if r.members[0].idle_since.is_some_and(|t| awake() - t >= 60.) => {
                match r.phase {
                    Phase::Planning if b.ask.is_none() => Some("请看任务和代码，用 ranch swarm split - 报分法。".into()),
                    Phase::Finishing => Self::Finish.text(r, to),
                    Phase::Building => building_reminder(r),
                    _ => None,
                }
            }
            Self::Reminder(j) if b.parts[*j].state == Working
                && b.parts[*j].file_wait.is_empty()
                && b.parts[*j].replies.waiting_for.is_empty() => {
                Some("停下已有一分钟。请继续本份工作，提交后用 ranch swarm done '说明' 或 ranch swarm done - 交活。".into())
            }
            Self::Question(n) if r.questions[n-1].answer.is_none() => Some(format!(
                "组长第 {n} 问：{}\n请用 ranch swarm answer {} {n} '回答'。要用户拿主意的请转问用户，回答不等于批准。",
                r.questions[n-1].text,r.id
            )),
            _ => None,
        }
    }
}

pub(super) fn leader_idle(r: &mut Room, i: usize) {
    let has_work = match r.phase {
        Phase::Planning => r.build().ask.is_none(),
        Phase::Building => building_reminder(r).is_some(),
        Phase::Finishing => true,
        _ => false,
    };
    let m = &mut r.members[i];
    let b = r.build.as_mut().unwrap();
    let time = awake();
    if b.leader_wait.pending(time) || !has_work || r.questions.iter().any(|q| q.answer.is_none()) {
        m.idle_since = None;
    } else if time - *m.idle_since.get_or_insert(time) >= 60. {
        if b.leader_reminders >= 2 {
            if m.state != "stuck" {
                let why = "已提醒组长两次，组长仍未继续";
                m.problem("stuck", why);
                b.opener_note(format!("{why}，请检查。"));
            }
            return;
        }
        if b.inbox[i].is_empty() {
            b.inbox[i].push(Letter::LeaderReminder);
        }
    }
    m.problem = None;
    m.state = "waiting".into();
}

pub(super) fn remind(r: &mut Room, i: usize, j: usize) {
    let time = awake();
    let m = &mut r.members[i];
    let b = r.build.as_mut().unwrap();
    let p = &mut b.parts[j];
    let waiting_for_reply = p.replies.pending(time);
    if !p.file_wait.is_empty() {
        m.idle_since = None;
        return;
    }
    let idle = time - *m.idle_since.get_or_insert(time);
    if waiting_for_reply || p.state != Working {
        return;
    }
    if !p.reminded && idle >= 60. {
        if !b.inbox[i]
            .letters
            .iter()
            .any(|l| matches!(l, Letter::Reminder(n) if *n==j))
        {
            b.inbox[i].push(Letter::Reminder(j));
        }
    } else if p.reminded && idle >= 4. {
        p.set(Stuck, Some("提醒后又停下，仍未交活".into()));
        b.leader_note(format!("第 {} 份提醒后仍未交活，请检查。", j + 1));
    }
}

// None is the opener. A new member can be added between polling and receipt.
pub(super) fn send(r: &mut Room, to: Option<usize>, poll: &Observation) -> Option<Child> {
    let b = r.build();
    let (name, inbox) = match to {
        Some(i) => (&r.members[i].agent, &b.inbox[i]),
        None => (&r.opened_by, &b.opener),
    };
    if poll.recent_input || awake() < inbox.retry_at {
        return None;
    }
    let interrupt = match poll.status {
        Status::Idle => false,
        Status::Failed if to.is_none() => false,
        Status::Busy if poll.steer && to.is_some() && !inbox.idle_only => true,
        _ => return None,
    };
    let next = inbox
        .letters
        .iter()
        .enumerate()
        .find_map(|(n, l)| l.text(r, to).map(|text| (n, text)));
    let skip = next.as_ref().map_or(inbox.letters.len(), |(n, _)| *n);
    let child = next.and_then(|(_, text)| {
        corral::deliver(name, &format!("swarm {} {text}", r.id), interrupt).ok()
    });
    let b = r.build_mut();
    to.map_or(&mut b.opener, |i| &mut b.inbox[i])
        .letters
        .drain(..skip);
    child
}

pub(super) fn receipt(r: &mut Room, to: Option<usize>, code: Option<i32>) {
    let b = r.build.as_mut().unwrap();
    let inbox = to.map_or(&mut b.opener, |i| &mut b.inbox[i]);
    if matches!(code, Some(7..=10)) {
        inbox.retry_at = awake() + 2.;
        inbox.idle_only |= code == Some(9);
        return;
    }
    // A lost receipt (including exit 3) can mean the text was already entered.
    inbox.idle_only = false;
    match (to, inbox.letters.pop_front()) {
        (Some(i), Some(Letter::Reminder(j)))
            if b.parts[j].state == Working && b.parts[j].file_wait.is_empty() =>
        {
            b.parts[j].reminded = true;
            r.members[i].idle_since = None;
        }
        // A successful command can race the receipt and has already reset the timer.
        (Some(i), Some(Letter::LeaderReminder)) if r.members[i].idle_since.take().is_some() => {
            b.leader_reminders += 1;
        }
        (Some(i), Some(Letter::Review(..) | Letter::Finish | Letter::Job(..))) => {
            r.members[i].idle_since = None
        }
        _ => {}
    }
}

pub(super) fn summary(r: &Room) -> String {
    let b = r.build();
    let missing = b.incomplete("没成的份");
    let mut text = format!(
        "swarm {} 已结束，收进 {} 份，{}。",
        r.id,
        b.collected(),
        if missing.is_empty() {
            "没成的份：无"
        } else {
            &missing
        }
    );
    if r.end_reason() == Some("halted")
        && let Some(msg) = r.messages.last()
    {
        text.push_str(&format!("组长叫停：{}。", msg.text));
    }
    if !b.repo_changes.is_empty() {
        text.push_str("主仓库工作区多出改动。");
    }
    for letter in &b.opener.letters {
        if let Letter::Note(note) = letter {
            text.push_str(note);
        }
    }
    text.push_str(&format!("请用 ranch swarm show {} 查看。", r.id));
    text
}

pub(super) fn notify(r: &Room) {
    corral::notify_opener(r, &summary(r));
}
