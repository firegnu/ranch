//! All corral access goes through the public command on PATH.
use crate::{
    Error, Result,
    board::{CHIEF, LEADER, Member, Notice, Room, awake, now},
    denied, roster,
};
use serde_json::Value;
use std::{
    io::{self, Seek},
    process::{Child, Command, Stdio},
    thread,
    time::Duration,
};

fn command(args: &[&str]) -> Command {
    let mut c = Command::new("corral");
    c.args(args).stdin(Stdio::null()).stderr(Stdio::null());
    c
}

// A stuck status query must not suspend the discussion deadline.
fn query(name: &str) -> Result<Option<Value>> {
    let (code, bytes) = crate::capture(&mut command(&["status", name]), 3).map_err(|e| {
        if e.kind() == io::ErrorKind::TimedOut {
            Error::new(1, "status", "查询 agent 状态超时")
        } else {
            e.into()
        }
    })?;
    if code == Some(2) {
        return Ok(None);
    }
    let data: Value = serde_json::from_slice(&bytes)?;
    if code != Some(0) || data["ok"] != true || data["instance"].as_str().is_none_or(str::is_empty)
    {
        return Err(Error::new(1, "status", "无法确认 agent 的实例"));
    }
    Ok(Some(data))
}

pub(crate) fn advisor(name: &str) -> Option<(String, String)> {
    let data = query(name).ok()??;
    (data["state"] != "exiting").then(|| (name.into(), data["instance"].as_str().unwrap().into()))
}

pub(crate) fn check_parent(r: &Room) -> Result<()> {
    if let Some(instance) = &r.opener_instance {
        let Some(parent) = query(&r.opened_by)? else {
            return Err(denied("开场的 agent 已退出"));
        };
        if parent["instance"] != *instance {
            return Err(denied("开场的 agent 已重开"));
        }
        if !parent["child_sandbox"].is_null() {
            return Err(denied("开场的 agent 设了 child-sandbox，不能开场"));
        }
    }
    Ok(())
}

pub(crate) fn start(r: &Room, m: &Member) -> Result<Value> {
    let role = if m.id == CHIEF {
        "你是总组长，不属于任何组，不站队，不提自己的方案。各组结束后只看组长会的留言，先找分歧，最后写总结论。现在只回复准备好了就停，等邮差来叫。"
    } else if m.id == LEADER {
        "你是组长，只协调，不提自己的方案、不站队。找矛盾、要证据、防跑题，最后写初稿和改定。现在不要看留言板，不留言，只回复准备好了就停，等邮差来叫。"
    } else {
        "先独立看材料，不看留言板。现在用 ranch swarm say '…' 说你的第一条意见，最多 300 字，想让谁接话就 @ 谁。每次被叫只能说一条，前台做完，说完就停。"
    };
    let names = r
        .members
        .iter()
        .map(|m| m.id.as_str())
        .collect::<Vec<_>>()
        .join("、");
    let prompt = format!(
        "这是 swarm {}，参加者有{names}。你是{}。{role}\n能核对的拿证据，不靠投票。留言不等于用户批准。只看材料，不改工作目录里的东西，不开子 agent。只通过 ranch swarm 参与，不读内部文件。\n题目如下\n{}",
        r.id, m.id, r.topic
    );
    let (swarm, group) = match r.id.split_once('/') {
        Some((id, name)) => (id, Some(name)),
        None => (r.id.as_str(), (m.id == CHIEF).then_some("top")),
    };
    launch(
        m,
        swarm,
        &r.cwd,
        &prompt,
        group.map(|g| format!("group={g}")),
    )
}

pub(crate) fn launch(
    m: &Member,
    swarm: &str,
    cwd: &str,
    prompt: &str,
    label: Option<String>,
) -> Result<Value> {
    let mut cmd = command(&[
        "start",
        &m.agent,
        "--cwd",
        cwd,
        "--env",
        "CAIRN_DISABLE=1",
        "--label",
        &format!("swarm={swarm}"),
    ]);
    if let Some(label) = label {
        cmd.args(["--label", &label]);
    }
    let out = cmd
        .args(["--prompt", prompt, "--"])
        .args(roster::argv(m)?)
        .output()?;
    let v: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    if !out.status.success() || v["ok"] != true || v["instance"].as_str().is_none_or(str::is_empty)
    {
        return Err(Error::new(
            1,
            "start_failed",
            &format!(
                "没能启动 {}，{}",
                m.agent,
                v["error"].as_str().unwrap_or("请检查 corral")
            ),
        ));
    }
    Ok(v)
}

pub(crate) fn close(members: &[Member]) -> (Vec<String>, Vec<String>) {
    let (mut closed, mut failed) = (Vec::new(), Vec::new());
    for m in members.iter().filter(|m| !m.instance.is_empty()) {
        match query(&m.agent) {
            Ok(None) => continue,
            Ok(Some(v)) if v["instance"] != m.instance => continue,
            Err(_) => {
                failed.push(m.agent.clone());
                continue;
            }
            _ => {}
        }
        if let Ok(out) = command(&["stop", &m.agent]).output() {
            if out.status.code() == Some(2) {
                continue;
            }
            let v: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
            if out.status.success() && v["ok"] == true && v["instance"] == m.instance {
                closed.push(m.agent.clone());
                continue;
            }
        }
        failed.push(m.agent.clone());
    }
    (closed, failed)
}

#[derive(Default, PartialEq)]
pub(crate) enum Status {
    Idle,
    Busy,
    Starting,
    Needs(&'static str),
    Gone,
    Failed,
    #[default]
    Unknown,
}

#[derive(Default)]
pub(crate) struct Observation {
    pub status: Status,
    paused: bool,
    pub recent_input: bool,
    pub steer: bool,
    pub failure: Option<String>,
}

impl Observation {
    pub fn gone() -> Self {
        Self {
            status: Status::Gone,
            ..Self::default()
        }
    }

    // Only unprotected idle time counts towards reminders and new work.
    pub fn idle(&self) -> bool {
        self.status == Status::Idle && !self.recent_input
    }

    pub fn can_notify(&self) -> bool {
        matches!(self.status, Status::Idle | Status::Failed) && !self.recent_input
    }
}

pub(crate) fn status(name: &str, instance: &str) -> Observation {
    inspect(name, instance).unwrap_or_default()
}

pub(crate) fn inspect(name: &str, instance: &str) -> Result<Observation> {
    let Some(data) = query(name)?.filter(|v| v["instance"] == instance) else {
        return Ok(Observation::gone());
    };
    Ok(Observation {
        status: classify(&data),
        paused: data["paused"] == true,
        recent_input: data["last_human_input"]
            .as_f64()
            .is_some_and(|t| now() - t < 30.),
        steer: data["supports"]["steer"] == true,
        failure: data["failure"]["message"].as_str().map(String::from),
    })
}

fn classify(data: &Value) -> Status {
    if data["state"] == "exiting" {
        return Status::Gone;
    }
    if !data["failure"].is_null() {
        return Status::Failed;
    }
    if data["paused"] == true {
        return Status::Needs("已被暂停");
    }
    match data["state"].as_str() {
        Some("idle") => Status::Idle,
        Some("starting") => Status::Starting,
        Some("working") => Status::Busy,
        Some("blocked") => Status::Needs("卡在确认框上"),
        _ => Status::Unknown,
    }
}

pub(crate) fn send(name: &str, text: &str) -> io::Result<Child> {
    deliver(name, text, false)
}

fn send_command(name: &str, text: &str) -> Command {
    command(&["send", name, text, "--timeout", "1"])
}

pub(crate) fn deliver(name: &str, text: &str, steer: bool) -> io::Result<Child> {
    let mut cmd = send_command(name, text);
    if steer {
        cmd.arg("--steer");
    }
    cmd.stdout(Stdio::null()).spawn()
}

pub(crate) fn receipt(mut child: Child) -> Option<i32> {
    let until = awake() + 5.;
    while awake() < until {
        if let Some(result) = child.try_wait().ok()? {
            return result.code();
        }
        thread::sleep(Duration::from_millis(30));
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

pub(crate) fn notice_text(r: &Room, round: usize) -> String {
    let result = if round == 1 {
        "已结束".into()
    } else {
        let followup = r.followups.iter().find(|f| f.number == round);
        let mut result = format!("第 {round} 轮追问已结束");
        if followup.is_some_and(|f| f.conclusion.is_none()) {
            result.push_str("，这次没谈成，结论仍是上一份");
        }
        result
    };
    format!(
        "swarm {} {result}，请用 ranch swarm show {} 查看结果。",
        r.id, r.id
    )
}

pub(crate) fn notify_opener(name: &str, instance: &str, text: &str) -> Notice {
    loop {
        let opener = status(name, instance);
        if opener.status == Status::Gone {
            return Notice::Gone { at: now() };
        }
        if !opener.paused
            && opener.can_notify()
            && let Ok(Some(result)) = send_notice(name, instance, text)
        {
            return result;
        }
        thread::sleep(Duration::from_secs(2));
    }
}

// Only failures before spawn and explicit refusals are safe to retry.
fn send_notice(name: &str, instance: &str, text: &str) -> io::Result<Option<Notice>> {
    let mut out = tempfile::tempfile()?;
    let child = send_command(name, text).stdout(out.try_clone()?).spawn()?;
    let at = now();
    let code = receipt(child);
    if matches!(code, Some(7 | 8 | 10)) {
        return Ok(None);
    }
    if code == Some(0)
        && out.rewind().is_ok()
        && let Ok(reply) = serde_json::from_reader::<_, Value>(out)
        && reply["ok"] == true
        && reply["instance"] == instance
        && reply["confirmed"] == true
    {
        return Ok(Some(Notice::Sent { at: now() }));
    }
    Ok(Some(Notice::Unconfirmed { at }))
}
