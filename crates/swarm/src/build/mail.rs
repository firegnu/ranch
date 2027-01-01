use super::{Build, State::*};
use crate::{
    Actor, Result,
    board::{self, Phase, Question, Room, awake, now},
    corral::{self, Status},
    denied, postman,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::VecDeque, path::Path, process::Child};

#[derive(Serialize, Deserialize)]
pub(super) enum Letter {
    Note(String),
    Return(u8, String),
    Review(usize, u8),
    Finish,
    Reminder,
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
    pub fn note(&mut self, text: String) {
        self.push(Letter::Note(text));
    }
    pub fn push(&mut self, letter: Letter) {
        self.letters.push_back(letter);
    }
}

impl Build {
    pub fn has_opener_mail(&self) -> bool {
        !self.inbox.last().unwrap().letters.is_empty()
    }
    pub fn leader_note(&mut self, text: String) {
        self.inbox[self.parts.len()].note(text);
    }
    pub fn opener_note(&mut self, text: String) {
        self.inbox[self.parts.len() + 1].note(text);
    }
    pub fn call_reviewer(&mut self) {
        if let Some(&i) = self.reviews.first() {
            self.inbox[self.parts.len()].push(Letter::Review(i, self.parts[i].returns));
        }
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
        let b = r.build_mut();
        let reply = b.parts.get_mut(j).is_some_and(|other| other.replied(&from));
        if !reply
            && let Some(p) = b.parts.get_mut(i)
            && matches!(p.state, Working | Stuck)
            && !p.waiting_for.contains(&name)
        {
            p.waiting_for.push(name);
            p.waiting_since.get_or_insert_with(awake);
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
        targets.push(r.members.len() - 1);
    }
    relay(r, &targets, &who.name, text);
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
        let opener = r.members.len();
        r.build_mut().inbox[opener].push(Letter::Question(n));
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

impl Letter {
    // The recipient may have acted via show before this letter could be delivered.
    fn text(&self, r: &Room, to: usize) -> Option<String> {
        let b = r.build();
        match self {
            Self::Note(s) => Some(s.clone()),
            Self::Return(attempt, why) if b.parts[to].state == Working && b.parts[to].returns == *attempt => {
                Some(format!("第 {} 份退回：{why}。修改并提交后请重新用 ranch swarm done - 交说明。",to+1))
            }
            Self::Review(i,attempt) if b.reviews.first() == Some(i) && b.parts[*i].returns==*attempt => {
                let n = i + 1;
                Some(format!(
                    "第 {n} 份已交，请用 ranch swarm show {} 看说明和分支，一次看一份。看完用 ranch swarm take {n} 或 ranch swarm back {n} '原因'。",
                    r.id
                ))
            }
            Self::Finish if r.phase == Phase::Finishing => {
                Some("能收的都已收齐，请按任务在结果 worktree 统一检查。有问题用 back 退回对应份，否则用 ranch swarm conclude 交四节结论。".into())
            }
            Self::LeaderReminder if r.members[to].idle_since.is_some_and(|t| awake() - t >= 60.) => {
                match r.phase {
                    Phase::Checking => Some("请继续核对拆法。对得上就用 ranch swarm ready 开工，拆错用 ranch swarm halt '原因' 报主控。".into()),
                    Phase::Finishing => Self::Finish.text(r, to),
                    _ => {
                        let &i = b.reviews.first()?;
                        Self::Review(i, b.parts[i].returns).text(r, to)
                    }
                }
            }
            Self::Reminder if b.parts[to].state == Working && b.parts[to].waiting_for.is_empty() => {
                Some("停下已有一分钟。请继续本份工作，提交后用 ranch swarm done - 交说明。".into())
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
    let m = &mut r.members[i];
    let b = r.build.as_mut().unwrap();
    let has_work = matches!(r.phase, Phase::Checking | Phase::Finishing) || !b.reviews.is_empty();
    if !has_work || r.questions.iter().any(|q| q.answer.is_none()) {
        m.idle_since = None;
    } else {
        let time = awake();
        if time - *m.idle_since.get_or_insert(time) >= 60. {
            if b.leader_reminders >= 2 {
                if m.state != "stuck" {
                    let why = "已提醒组长两次，组长仍未继续";
                    m.problem("stuck", why);
                    b.opener_note(format!("{why}，请检查。"));
                }
                return;
            }
            if b.inbox[i].letters.is_empty() {
                b.inbox[i].push(Letter::LeaderReminder);
            }
        }
    }
    m.problem = None;
    m.state = "waiting".into();
}

pub(super) fn remind(r: &mut Room, i: usize) {
    let time = awake();
    let m = &mut r.members[i];
    let b = r.build.as_mut().unwrap();
    let p = &mut b.parts[i];
    if p.waiting_since.is_some_and(|t| time - t >= 600.) {
        p.waiting_for.clear();
        p.waiting_since = None;
    }
    let idle = time - *m.idle_since.get_or_insert(time);
    if p.state != Working || !p.waiting_for.is_empty() {
        return;
    }
    if !p.reminded && idle >= 60. {
        if !b.inbox[i]
            .letters
            .iter()
            .any(|l| matches!(l, Letter::Reminder))
        {
            b.inbox[i].push(Letter::Reminder);
        }
    } else if p.reminded && idle >= 4. {
        p.set(Stuck, Some("提醒后又停下，仍未交活".into()));
        b.leader_note(format!("第 {} 份提醒后仍未交活，请检查。", i + 1));
    }
}

pub(super) fn send(r: &mut Room, i: usize, status: &Status, steer: bool) -> Option<Child> {
    let opener = i == r.members.len();
    let name = if opener {
        &r.opened_by
    } else {
        &r.members[i].agent
    };
    let inbox = &r.build().inbox[i];
    let interrupt = *status == Status::Busy && steer && !opener && !inbox.idle_only;
    if awake() < inbox.retry_at
        || !(*status == Status::Idle || interrupt || (opener && *status == Status::Failed))
    {
        return None;
    }
    while let Some(letter) = r.build().inbox[i].letters.front() {
        if let Some(text) = letter.text(r, i) {
            let prompt = format!("swarm {} {text}", r.id);
            return corral::deliver(name, &prompt, interrupt).ok();
        }
        r.build.as_mut().unwrap().inbox[i].letters.pop_front();
    }
    None
}

pub(super) fn receipt(r: &mut Room, i: usize, code: Option<i32>) {
    let b = r.build.as_mut().unwrap();
    let inbox = &mut b.inbox[i];
    if matches!(code, Some(7..=10)) {
        inbox.retry_at = awake() + 2.;
        inbox.idle_only |= code == Some(9);
        return;
    }
    // A lost receipt (including exit 3) can mean the text was already entered.
    inbox.idle_only = false;
    match inbox.letters.pop_front() {
        Some(Letter::Reminder) if b.parts[i].state == Working => {
            b.parts[i].reminded = true;
            r.members[i].idle_since = None;
        }
        // A successful command can race the receipt and has already reset the timer.
        Some(Letter::LeaderReminder) if r.members[i].idle_since.take().is_some() => {
            b.leader_reminders += 1;
        }
        Some(Letter::Review(..) | Letter::Finish) => r.members[i].idle_since = None,
        _ => {}
    }
}

pub(super) fn summary(r: &Room) -> String {
    let b = r.build();
    let missing = b.missing();
    let mut text = format!(
        "swarm {} 已结束，收进 {} 份，没成的份：{}。",
        r.id,
        b.collected(),
        if missing.is_empty() { "无" } else { &missing }
    );
    if r.end_reason() == Some("halted")
        && let Some(msg) = r.messages.last()
    {
        text.push_str(&format!("组长叫停：{}。", msg.text));
    }
    if !b.repo_changes.is_empty() {
        text.push_str("主仓库工作区多出改动。");
    }
    for letter in &b.inbox[r.members.len()].letters {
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
