//! All corral access goes through the public command on PATH.
use crate::{
    Error, Result,
    board::{LEADER, Member, Room, awake, now},
    denied,
};
use serde_json::Value;
use std::{
    io::{self, Read, Seek},
    process::{Child, Command, Stdio},
    thread,
    time::Duration,
};

fn command(args: &[&str]) -> Command {
    let mut c = Command::new("corral");
    c.args(args).stdin(Stdio::null()).stderr(Stdio::null());
    c
}

// A stuck status query must not suspend the discussion deadline. Status can
// include long questions, so don't wait for exit with a full pipe.
fn query(name: &str) -> Result<Option<Value>> {
    let mut out = tempfile::tempfile()?;
    let mut child = command(&["status", name])
        .stdout(out.try_clone()?)
        .spawn()?;
    let until = awake() + 3.;
    let code = loop {
        if let Some(status) = child.try_wait()? {
            break status.code();
        }
        if awake() >= until {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::new(1, "status", "查询 agent 状态超时"));
        }
        thread::sleep(Duration::from_millis(10));
    };
    if code == Some(2) {
        return Ok(None);
    }
    out.rewind()?;
    let mut bytes = Vec::new();
    out.read_to_end(&mut bytes)?;
    let data: Value = serde_json::from_slice(&bytes)?;
    if code != Some(0) || data["ok"] != true || data["instance"].as_str().is_none_or(str::is_empty)
    {
        return Err(Error::new(1, "status", "无法确认 agent 的实例"));
    }
    Ok(Some(data))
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
    let argv: &[&str] = match m.id.as_str() {
        "claude" | LEADER => &["claude", "--dangerously-skip-permissions"],
        "codex" => &["codex", "--yolo", "--disable", "memories"],
        "agy" => &["agy", "--dangerously-skip-permissions"],
        "canter" => &["canter", "--yolo"],
        _ => unreachable!(),
    };
    let role = if m.id == LEADER {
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
    let out = command(&[
        "start",
        &m.agent,
        "--cwd",
        &r.cwd,
        "--env",
        "CAIRN_DISABLE=1",
        "--label",
        &format!("swarm={}", r.id),
        "--prompt",
        &prompt,
        "--",
    ])
    .args(argv)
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

#[derive(PartialEq)]
pub(crate) enum Status {
    Idle,
    Busy,
    Starting,
    Needs(&'static str),
    Gone,
    Failed,
    Unknown,
}

pub(crate) fn status(name: &str, instance: &str) -> Status {
    checked_status(name, instance).unwrap_or(Status::Unknown)
}

pub(crate) fn checked_status(name: &str, instance: &str) -> Result<Status> {
    let Some(data) = query(name)?.filter(|v| v["instance"] == instance) else {
        return Ok(Status::Gone);
    };
    if data["state"] == "exiting" {
        return Ok(Status::Gone);
    }
    if !data["failure"].is_null() {
        return Ok(Status::Failed);
    }
    if data["paused"] == true {
        return Ok(Status::Needs("已被暂停"));
    }
    if data["last_human_input"]
        .as_f64()
        .is_some_and(|t| now() - t < 30.)
    {
        return Ok(Status::Needs("用户刚在窗口里输入过"));
    }
    Ok(match data["state"].as_str() {
        Some("idle") => Status::Idle,
        Some("starting") => Status::Starting,
        Some("working") => Status::Busy,
        Some("blocked") => Status::Needs("卡在确认框上"),
        _ => Status::Unknown,
    })
}

pub(crate) fn send(name: &str, text: &str) -> io::Result<Child> {
    command(&["send", name, text, "--timeout", "1"])
        .stdout(Stdio::null())
        .spawn()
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

pub(crate) fn notify(r: &Room, round: usize) {
    let Some(instance) = &r.opener_instance else {
        return;
    };
    let until = awake() + 600.;
    let text = format!(
        "swarm {} 第 {round} 轮已结束，请用 ranch swarm show {} 查看结果。",
        r.id, r.id
    );
    while awake() < until {
        match status(&r.opened_by, instance) {
            Status::Gone => return,
            Status::Idle | Status::Failed => {
                if awake() >= until {
                    return;
                }
                let Ok(child) = send(&r.opened_by, &text) else {
                    return;
                };
                if !matches!(receipt(child), Some(7 | 8 | 10)) {
                    return;
                }
            }
            _ => {}
        }
        thread::sleep(Duration::from_secs(2));
    }
}
