use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::symlink,
    path::Path,
    process::{Command, Stdio},
    sync::OnceLock,
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

struct Home(TempDir);

impl Home {
    fn new() -> Self {
        static FAKE: OnceLock<TempDir> = OnceLock::new();
        let fake = FAKE.get_or_init(|| {
            let dir = tempfile::tempdir().unwrap();
            assert!(
                Command::new("rustc")
                    .arg("--edition=2024")
                    .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/corral.rs"))
                    .arg("-o")
                    .arg(dir.path().join("corral"))
                    .status()
                    .unwrap()
                    .success()
            );
            dir
        });
        let dir = tempfile::tempdir().unwrap();
        symlink(fake.path().join("corral"), dir.path().join("corral")).unwrap();
        Self(dir)
    }

    fn file(&self, key: &str, value: &str) {
        fs::write(self.0.path().join(key), value).unwrap();
    }

    fn read(&self, key: &str) -> String {
        fs::read_to_string(self.0.path().join(key)).unwrap_or_default()
    }

    fn command(&self, actor: Option<&Value>) -> Command {
        // Like the deploy tests, use the workspace binary built by --all-targets.
        let exe = std::env::current_exe().unwrap();
        let mut c = Command::new(exe.parent().unwrap().parent().unwrap().join("ranch"));
        c.env_clear()
            .env("HOME", self.0.path())
            .env("CORRAL_HOME", self.0.path())
            .env("PATH", self.0.path())
            .current_dir(self.0.path())
            .arg("swarm");
        if let Some(m) = actor {
            c.env("CORRAL_NAME", m["agent"].as_str().unwrap())
                .env("CORRAL_INSTANCE", m["instance"].as_str().unwrap());
        }
        c
    }

    fn run(&self, actor: Option<&Value>, args: &[&str], code: i32) -> Value {
        let out = self.command(actor).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
        let data: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(data["ok"], code == 0, "{data}");
        data
    }

    fn start(&self, names: &str) -> Value {
        self.run(None, &["start", "题目", "--with", names], 0)
    }

    fn until(&self, condition: impl Fn(&Value) -> bool) -> Value {
        let start = Instant::now();
        loop {
            let s = self.run(None, &["show"], 0);
            if condition(&s) {
                return s;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "{s}");
            thread::sleep(Duration::from_millis(80));
        }
    }
}

#[test]
fn guide_prints_markdown() {
    let h = Home::new();
    let out = h.command(None).arg("guide").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, include_bytes!("../src/guide.md"));
}

#[test]
fn say_help_does_not_post_or_use_the_turn() {
    let h = Home::new();
    let s = h.start("claude,codex");
    let codex = &s["members"][1];
    h.run(Some(codex), &["say", "--help"], 2);
    assert_eq!(h.run(Some(codex), &["say", "第一条"], 0)["n"], 1);
    h.run(None, &["stop"], 0);
    h.until(|r| r["postman"] == "exited");
}

#[test]
fn task_and_cwd_survive_close_and_old_rooms_have_no_task() {
    let h = Home::new();
    let task = " P5-266 / 看板 ";
    let args = &["start", "题目", "--with", "claude,codex", "--task"][..];
    let s = h.run(None, &[args, &[task]].concat(), 0);
    let id = s["id"].as_str().unwrap();
    let check = |expected: Value| {
        let show = h.run(None, &["show", id], 0);
        let ls = h.run(None, &["ls"], 0);
        for room in [&show, &ls["swarms"][0]] {
            assert_eq!(room.get("task"), Some(&expected));
            assert_eq!(room["cwd"], s["cwd"]);
        }
    };
    assert_eq!(s["task"], task);
    for name in ["claude", "codex", "leader"] {
        let start = h.read(&format!("{name}.start"));
        assert!(!start.contains("P5-266") && !start.contains("task="));
    }
    check(json!(task));
    h.run(None, &["stop"], 0);
    h.until(|r| r["postman"] == "exited");
    h.run(None, &["close"], 0);
    check(json!(task));

    let path = format!(".ranch/swarm/{id}/state.json");
    let mut old: Value = serde_json::from_str(&h.read(&path)).unwrap();
    old.as_object_mut().unwrap().remove("task");
    h.file(&path, &old.to_string());
    check(Value::Null);

    h.run(None, &[args, &[""]].concat(), 2);
    h.run(None, &[args, &[task, "--task", task]].concat(), 2);
    let plain = h.start("claude,codex");
    assert_eq!(plain.get("task"), Some(&Value::Null));
    h.run(None, &["stop"], 0);
    h.run(None, &["close"], 0);
}

#[test]
fn parallel_first_round_and_close_only_our_instances() {
    let h = Home::new();
    let s = h.start("claude,codex,agy,canter");
    let members = s["members"].as_array().unwrap();
    assert_eq!(members.len(), 5);
    assert_eq!(s["phase"], "first_round");
    for m in members {
        for args in [
            &["show"][..],
            &["watch"],
            &["stop"],
            &["close"],
            &["tell", "hi"],
            &["start", "x", "--with", "agy,codex"],
        ] {
            h.run(Some(m), args, 4);
        }
    }
    h.run(None, &["close"], 4);
    h.run(None, &["tell", "先别看"], 0);
    let mut impostor = members[0].clone();
    impostor["instance"] = json!("new");
    h.run(Some(&impostor), &["say", "冒名"], 4);
    thread::scope(|scope| {
        for m in &members[..4] {
            scope.spawn(|| {
                let text = m["id"].as_str().unwrap();
                h.run(Some(m), &["say", text], 0);
                h.run(Some(m), &["say", "又说"], 4);
            });
        }
    });
    let data = h.run(None, &["show", "--after", "1"], 0);
    assert_eq!(data["last_n"], 5);
    for (i, msg) in data["messages"].as_array().unwrap().iter().enumerate() {
        assert_eq!(msg["n"], i + 2);
        assert_eq!(msg["text"], msg["from"]);
    }
    h.run(None, &["stop"], 0);
    h.run(Some(&members[1]), &["say", "迟到"], 4);
    h.file("claude.instance", "other");
    h.file("agy.reject", "yes");
    let partial = h.run(None, &["close"], 1);
    assert_eq!(partial["failed"], json!([members[2]["agent"]]));
    assert_eq!(h.run(None, &["show"], 0)["phase"], "ended");
    h.file("agy.reject", "");
    h.run(None, &["close"], 0);
    assert!(h.read("claude.stop").is_empty());
    let id = s["id"].as_str().unwrap();
    assert_eq!(h.run(None, &["show", id], 0)["phase"], "closed");
    h.run(None, &["tell", id, "hi"], 4);
    h.run(None, &["show"], 3);
}

#[test]
fn rollback_and_parent_policy() {
    let h = Home::new();
    let parent = json!({"agent":"ranch/main","instance":"parent"});
    h.file("main.instance", "parent");
    h.file("main.wall", "dev");
    let args = ["start", "题目", "--with", "claude,agy"];
    h.run(Some(&parent), &args, 4);
    assert!(h.read("claude.start").is_empty());
    h.file("agy.reject", "yes");
    h.run(None, &args, 1);
    assert!(!h.read("claude.stop").is_empty());
    assert!(h.read("agy.stop").is_empty());
    assert!(h.read("leader.start").is_empty());
    assert_eq!(h.run(None, &["ls"], 0)["swarms"], json!([]));
}

const DRAFT: &str = "## 答案\n甲\n## 怎么验证的\n查材料\n## 没谈拢的\n无\n## 关键留言\n#1\n";

fn conclude(h: &Home, leader: &Value, text: &str, code: i32) {
    let mut p = h
        .command(Some(leader))
        .arg("conclude")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    let out = p.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(code), "{out:?}");
}

#[test]
fn discussion_busy_unknown_silent_late_and_departed() {
    let h = Home::new();
    let s = h.start("claude,codex,agy");
    let m = s["members"].as_array().unwrap();
    for a in m {
        h.file(
            &format!(
                "{}.state",
                if a["id"] == "组长" {
                    "leader"
                } else {
                    a["id"].as_str().unwrap()
                }
            ),
            "idle",
        );
    }
    h.file("agy.instance", "");
    h.file("codex.refuse", "7");
    h.run(None, &["tell", "@codex 去查"], 0);
    for a in &m[..2] {
        h.run(Some(a), &["say", "第一条"], 0);
    }
    h.until(|r| r["members"][2]["state"] == "gone" && !h.read("codex.attempt").is_empty());
    assert!(h.read("codex.sent").is_empty());
    h.file("codex.unknown", "yes");
    h.file("codex.refuse", "");
    h.until(|_| !h.read("codex.sent").is_empty());
    assert!(h.read("codex.sent").contains("去查"));
    h.file("codex.state", "idle");
    h.until(|_| !h.read("claude.sent").is_empty());
    assert_eq!(h.read("codex.sent").lines().count(), 1);
    h.run(Some(&m[1]), &["say", "补交"], 0);
    h.run(Some(&m[1]), &["say", "又补交"], 4);
    assert!(h.read("agy.sent").is_empty());
    h.file("claude.instance", "new");
    let end = h.until(|r| r["phase"] == "ended");
    assert_eq!(end["end_reason"], "failed");
}

#[test]
fn coordination_review_and_revision() {
    let h = Home::new();
    h.file("main.instance", "original");
    let parent = json!({"agent":"ranch/main","instance":"original"});
    let s = h.run(
        Some(&parent),
        &["start", "题目", "--with", "canter,codex,agy"],
        0,
    );
    let m = s["members"].as_array().unwrap();
    let leader = &m[3];
    for a in &m[..3] {
        h.run(Some(a), &["say", "证据"], 0);
        h.file(&format!("{}.state", a["id"].as_str().unwrap()), "idle");
    }
    h.file("leader.state", "idle");
    h.until(|_| !h.read("leader.sent").is_empty());
    assert!(h.read("leader.sent").contains("证据"));
    h.run(Some(leader), &["say", "【收场】"], 0);
    h.file("leader.state", "idle");
    h.until(|r| r["phase"] == "concluding" && h.read("leader.sent").lines().count() == 2);
    conclude(&h, leader, "## 答案\n不齐", 4);
    conclude(&h, leader, DRAFT, 0);
    h.run(Some(&parent), &["tell", "请看第二条"], 0);
    h.run(
        Some(&json!({"agent":"ranch/main","instance":"new"})),
        &["tell", "冒名"],
        4,
    );
    h.until(|_| {
        ["canter", "codex", "agy"]
            .iter()
            .all(|id| h.read(&format!("{id}.sent")).contains("关键留言"))
    });
    for a in &m[..3] {
        h.run(Some(a), &["say", "同意"], 0);
    }
    h.file("leader.state", "idle");
    let revising =
        h.until(|r| r["phase"] == "revising" && h.read("leader.sent").contains("请看第二条"));
    assert_eq!(revising["messages"][4]["role"], "opener");
    h.run(None, &["tell", "太迟"], 4);
    conclude(&h, leader, &DRAFT.replace("甲", "乙"), 0);
    let notifying = h.run(None, &["show"], 0);
    h.file("main.state", "idle");
    assert_eq!(notifying["phase"], "ended");
    assert_eq!(notifying["postman"], "running");
    let end = h.until(|r| r["postman"] == "exited" && !h.read("main.sent").is_empty());
    assert_eq!(end["end_reason"], "done");
    assert_eq!(end["draft"], DRAFT);
    assert_eq!(end["conclusion"], DRAFT.replace("甲", "乙"));
    let out = h.command(None).arg("watch").output().unwrap();
    assert!(String::from_utf8(out.stdout).unwrap().contains("乙"));
}

#[test]
fn a_silent_turn_yields_to_the_next_member() {
    let h = Home::new();
    let s = h.start("claude,codex");
    let m = &s["members"];
    h.run(Some(&m[0]), &["say", "先说"], 0);
    h.run(Some(&m[1]), &["say", "后说"], 0);
    h.file("claude.state", "idle");
    h.file("codex.state", "idle");
    h.until(|_| !h.read("claude.sent").is_empty());
    h.file("claude.state", "idle");
    h.until(|_| h.read("claude.sent").lines().count() == 2 || !h.read("codex.sent").is_empty());
    h.run(None, &["stop"], 0);
    assert_eq!(h.read("claude.sent").lines().count(), 1);
    assert_eq!(h.read("codex.sent").lines().count(), 1);
}

#[test]
fn recent_input_skips_turns_without_hiding_real_problems() {
    let h = Home::new();
    for name in ["claude", "codex", "leader"] {
        h.file(&format!("{name}.input_age"), "29");
    }
    h.file("leader.state", "blocked");
    h.file("codex.paused", "yes");
    let s = h.start("claude,codex");
    let m = &s["members"];
    let r = h.until(|r| r["members"][2]["state"] == "needs_you");
    assert_eq!(r["members"][0]["state"], "thinking");
    assert!(r["members"][0]["problem"].is_null());
    assert_eq!(r["members"][1]["state"], "needs_you");
    assert_eq!(r["members"][1]["problem"], "已被暂停");
    assert_eq!(r["members"][2]["problem"], "卡在确认框上");

    // Skip the explicitly requested member, just as before.
    h.file("claude.state", "idle");
    h.file("codex.paused", "");
    h.file("codex.input_age", "31");
    h.file("codex.state", "idle");
    h.run(None, &["tell", "@claude 请核对"], 0);
    h.run(Some(&m[0]), &["say", "甲"], 0);
    h.run(Some(&m[1]), &["say", "乙"], 0);
    let r = h.until(|r| {
        r["members"][1]["turns_left"] != m[1]["turns_left"] && !h.read("codex.sent").is_empty()
    });
    assert_eq!(r["members"][0]["state"], "waiting");
    assert!(r["members"][0]["problem"].is_null());
    assert!(h.read("claude.attempt").is_empty());

    // Don't wait for a pending reply from a member the user just touched.
    // Input racing the pre-send check (exit 8) must also leave no alert.
    h.file("codex.input_age", "1");
    h.file("claude.refuse", "8");
    h.file("claude.input_age", "31");
    h.until(|_| !h.read("claude.attempt").is_empty());
    let r = h.until(|r| r["members"][0]["turns_left"] == m[0]["turns_left"]);
    assert_eq!(r["members"][0]["state"], "waiting");
    assert!(r["members"][0]["problem"].is_null());
    h.file("claude.refuse", "");
    h.until(|_| !h.read("claude.sent").is_empty());
    h.run(None, &["stop"], 0);
    h.until(|r| r["postman"] == "exited");
}

#[test]
fn blocked_member_does_not_prevent_the_others_from_speaking() {
    let h = Home::new();
    let s = h.start("agy,codex");
    let m = &s["members"];
    h.file("agy.state", "blocked");
    h.file("codex.state", "idle");
    h.run(None, &["tell", "@agy 核对一下"], 0);
    h.run(Some(&m[0]), &["say", "我先说"], 0);
    h.run(Some(&m[1]), &["say", "我再说"], 0);
    h.until(|r| r["members"][0]["state"] == "needs_you" && !h.read("codex.sent").is_empty());
    assert!(h.read("agy.sent").is_empty());
    h.run(None, &["tell", "@组长 收场吧"], 0);
    h.file("leader.state", "idle");
    h.until(|r| r["phase"] == "concluding" && h.read("leader.sent").contains("收场吧"));
    h.run(None, &["stop"], 0);
    conclude(&h, &m[2], DRAFT, 4);
    assert!(h.run(None, &["show"], 0)["conclusion"].is_null());
}

// Move only this fixture's awake-clock origins back, under the same write lock
// as the postman. Wait for it to publish a tick at the new time.
fn advance(h: &Home, s: &Value, seconds: u64) -> Value {
    let dir =
        h.0.path()
            .join(".ranch/swarm")
            .join(s["id"].as_str().unwrap());
    let lock = fs::File::open(dir.join("write.lock")).unwrap();
    lock.lock().unwrap();
    let path = dir.join("state.json");
    let mut r: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let elapsed = r["elapsed"].as_u64().unwrap() + seconds;
    for field in ["started_tick", "review_started_tick"] {
        if let Some(t) = r[field].as_f64() {
            r[field] = json!(t - seconds as f64);
        }
    }
    let tmp = tempfile::NamedTempFile::new_in(dir).unwrap();
    serde_json::to_writer(tmp.as_file(), &r).unwrap();
    tmp.persist(path).unwrap();
    drop(lock);
    h.until(|v| v["elapsed"].as_u64().unwrap() >= elapsed)
}

#[test]
fn first_round_waits_eight_minutes_then_bypasses_busy_and_blocked_members() {
    let h = Home::new();
    let s = h.start("agy,codex,canter");
    h.file("agy.state", "blocked");
    h.file("canter.state", "blocked");
    h.file("codex.state", "idle");
    h.run(Some(&s["members"][1]), &["say", "@agy 请核对"], 0);
    h.until(|r| r["members"][0]["state"] == "needs_you" && r["members"][2]["state"] == "needs_you");
    assert_eq!(advance(&h, &s, 460)["phase"], "first_round");
    h.run(Some(&s["members"][0]), &["show"], 4);
    h.file("agy.state", "working");
    let r = advance(&h, &s, 20);
    assert_eq!(r["phase"], "discussing");
    h.until(|_| !h.read("codex.sent").is_empty());
    h.run(Some(&s["members"][0]), &["say", "迟到的第一条"], 0);
    h.run(None, &["stop"], 0);
}

fn drafting(h: &Home) -> Value {
    let s = h.run(
        None,
        &[
            "start",
            "题目",
            "--with",
            "agy,codex,canter",
            "--turns",
            "1",
        ],
        0,
    );
    for m in &s["members"].as_array().unwrap()[..3] {
        h.run(Some(m), &["say", "第一轮证据"], 0);
    }
    h.file("leader.state", "idle");
    h.until(|r| r["phase"] == "concluding" && !h.read("leader.sent").is_empty())
}

#[test]
fn review_has_its_own_four_minutes_for_unsent_and_unanswered_calls() {
    let h = Home::new();
    let s = drafting(&h);
    advance(&h, &s, 500);
    h.file("agy.state", "blocked");
    h.file("codex.state", "idle");
    h.file("canter.state", "idle");
    conclude(&h, &s["members"][3], DRAFT, 0);
    h.file("leader.state", "idle");
    h.until(|_| !h.read("canter.sent").is_empty());
    h.run(Some(&s["members"][1]), &["say", "过目意见"], 0);
    assert_eq!(advance(&h, &s, 220)["phase"], "reviewing");
    let r = advance(&h, &s, 20);
    assert_eq!(r["phase"], "revising");
    h.until(|_| h.read("leader.sent").contains("过目意见"));
    h.run(Some(&s["members"][2]), &["say", "迟到的过目意见"], 0);
    h.run(None, &["stop"], 0);
}

fn retry(h: &Home, calls: usize, evidence: &str) {
    let start = Instant::now();
    h.file("leader.state", "idle");
    h.until(|_| h.read("leader.sent").lines().count() == calls);
    assert!(start.elapsed() >= Duration::from_secs(4));
    let sent = h.read("leader.sent");
    let prompt = sent.lines().last().unwrap();
    assert!(
        prompt.contains("还没收到") && prompt.contains("ranch swarm conclude"),
        "{prompt}"
    );
    assert!(prompt.contains(evidence), "{prompt}");
}

fn exhaust(h: &Home, calls: usize, draft: Value) {
    h.file("leader.state", "idle");
    let end = h.until(|r| r["phase"] == "ended");
    assert_eq!(h.read("leader.sent").lines().count(), calls);
    assert_eq!(end["end_reason"], "failed");
    assert_eq!(end["draft"], draft);
    assert!(end["conclusion"].is_null());
}

#[test]
fn missing_draft_fails_after_two_reminders() {
    let h = Home::new();
    let s = drafting(&h);
    conclude(&h, &s["members"][3], "## 答案\n缺节", 4);
    retry(&h, 2, "第一轮证据");
    retry(&h, 3, "第一轮证据");
    exhaust(&h, 3, Value::Null);
}

#[test]
fn revision_has_two_fresh_reminders_with_the_draft_and_review_comments() {
    let h = Home::new();
    let s = drafting(&h);
    for id in ["agy", "codex", "canter"] {
        h.file(&format!("{id}.state"), "idle");
    }
    conclude(&h, &s["members"][3], DRAFT, 0);
    h.until(|_| !h.read("canter.sent").is_empty());
    for m in &s["members"].as_array().unwrap()[..3] {
        h.run(Some(m), &["say", "过目请改第二段"], 0);
    }
    h.file("leader.state", "idle");
    h.until(|_| h.read("leader.sent").lines().count() == 2);
    for n in [3, 4] {
        retry(&h, n, "过目请改第二段");
        assert!(h.read("leader.sent").lines().last().unwrap().contains("甲"));
    }
    exhaust(&h, 4, json!(DRAFT));
}

fn finish_round(h: &Home, final_text: &str) -> Value {
    h.file("leader.state", "idle");
    let s = h.until(|r| r["phase"] == "concluding" && !h.read("leader.sent").is_empty());
    let members = s["members"].as_array().unwrap();
    let leader = &members[2];
    conclude(h, leader, DRAFT, 0);
    for m in &members[..2] {
        let name = m["id"].as_str().unwrap();
        h.file(&format!("{name}.state"), "idle");
        h.until(|_| h.read(&format!("{name}.sent")).contains("组长初稿"));
        h.run(Some(m), &["say", "同意"], 0);
    }
    h.file("leader.state", "idle");
    h.until(|r| r["phase"] == "revising" && h.read("leader.sent").contains("改定结论"));
    conclude(h, leader, final_text, 0);
    h.run(None, &["show"], 0)
}

fn completed(h: &Home, opener: Option<&Value>) -> Value {
    let s = h.run(
        opener,
        &["start", "题目", "--with", "claude,codex", "--turns", "1"],
        0,
    );
    for m in &s["members"].as_array().unwrap()[..2] {
        h.run(Some(m), &["say", "第一条"], 0);
    }
    let end = finish_round(h, &DRAFT.replace("甲", "原结论"));
    if opener.is_some() {
        return end;
    }
    h.until(|r| r["postman"] == "exited")
}

fn busy_opener(h: &Home) -> Value {
    h.file("main.instance", "original");
    let opener = json!({"agent":"ranch/main","instance":"original"});
    let args = ["start", "题目", "--with", "claude,codex"];
    h.run(Some(&opener), &args, 0);
    h.run(None, &["stop"], 0);
    // One status check at startup, then at least one while waiting to notify.
    h.until(|_| h.read("main.status").lines().count() >= 2)
}

#[test]
fn r101_busy_opener_receives_one_notice_when_idle() {
    let h = Home::new();
    let waiting = busy_opener(&h);
    assert!(h.read("main.attempt").is_empty());
    h.file("main.state", "idle");
    let end = h.until(|r| r["postman"] == "exited");
    assert!(waiting["ended_at"].is_number());
    assert_eq!(waiting["postman"], "running");
    assert_eq!(waiting["notice"], json!({"state":"waiting","at":null}));
    assert_eq!(end["notice"]["state"], "sent");
    assert!(end["notice"]["at"].as_f64().unwrap() >= end["ended_at"].as_f64().unwrap());
    assert_eq!(h.read("main.sent").lines().count(), 1);
}

#[test]
fn r101_replaced_opener_and_unconfirmed_delivery_are_final() {
    for (state, count) in [("gone", 0), ("unconfirmed", 1)] {
        let h = Home::new();
        busy_opener(&h);
        if state == "gone" {
            h.file("main.instance", "replacement");
        } else {
            h.file("main.unknown", "yes");
        }
        h.file("main.state", "idle");
        let end = h.until(|r| r["postman"] == "exited");
        assert_eq!(end["notice"]["state"], state);
        assert!(end["notice"]["at"].as_f64().unwrap() >= end["ended_at"].as_f64().unwrap());
        assert_eq!(h.read("main.attempt").lines().count(), count);
        assert_eq!(h.read("main.sent").lines().count(), count);
    }
}

#[test]
fn r101_two_pending_notices_survive_follow_up_and_close() {
    let h = Home::new();
    h.file("main.instance", "original");
    h.file("main.unconfirmed", "第 2 轮");
    let opener = json!({"agent":"ranch/main","instance":"original"});
    let first = completed(&h, Some(&opener));
    let id = first["id"].as_str().unwrap();
    let asked = h.run(None, &["ask", id, "还有呢？"], 0);
    h.run(None, &["stop", id], 0);
    h.run(None, &["close", id], 0);
    let closed = h.run(None, &["show", id], 0);
    assert!(h.read("main.sent").is_empty());
    let dir = format!(".ranch/swarm/{id}");
    let start = Instant::now();
    h.file("main.state", "idle");
    while h.read(&format!("{dir}/postman.lock")).is_empty()
        || h.read(&format!("{dir}/postman-2.lock")).is_empty()
    {
        assert!(start.elapsed() < Duration::from_secs(20));
        if !h.read("main.sent").is_empty() {
            h.file("main.state", "idle");
        }
        thread::sleep(Duration::from_millis(80));
    }
    let sent = h.read("main.sent");
    assert_eq!(sent.lines().count(), 2);
    assert_eq!(sent.matches(&format!("swarm {id} 已结束")).count(), 1);
    assert_eq!(sent.matches("第 2 轮追问已结束").count(), 1);
    assert_eq!(first["notice"]["state"], "waiting");
    assert_eq!(asked.get("notice"), Some(&Value::Null));
    assert_eq!(closed["notice"]["state"], "waiting");
    let end = h.run(None, &["show", id], 0);
    assert_eq!(end["phase"], "closed");
    assert_eq!(end["notice"]["state"], "unconfirmed");
    let state: Value = serde_json::from_str(&h.read(&format!("{dir}/state.json"))).unwrap();
    assert_eq!(state["notices"]["1"]["state"], "sent");
    assert_eq!(state["notices"]["2"], end["notice"]);
}

#[test]
fn r101_user_and_legacy_rooms_distinguish_none_from_null() {
    let h = Home::new();
    let s = h.start("claude,codex");
    let id = s["id"].as_str().unwrap();
    h.run(None, &["stop"], 0);
    let end = h.until(|r| r["postman"] == "exited");
    assert_eq!(s.get("notice"), Some(&Value::Null));
    assert_eq!(end["notice"], json!({"state":"none","at":null}));
    let path = format!(".ranch/swarm/{id}/state.json");
    let mut old: Value = serde_json::from_str(&h.read(&path)).unwrap();
    old.as_object_mut().unwrap().remove("notices");
    h.file(&path, &old.to_string());
    let show = h.run(None, &["show"], 0);
    assert_eq!(show.get("notice"), Some(&Value::Null));
    let ls = h.run(None, &["ls"], 0);
    assert!(ls["swarms"][0].get("notice").is_none());
    h.run(None, &["close"], 0);
    let closed = h.run(None, &["show", id], 0);
    assert_eq!(closed.get("notice"), Some(&Value::Null));
}

#[test]
fn follow_up_keeps_the_previous_conclusion_until_revision() {
    let h = Home::new();
    let first = completed(&h, None);
    for name in ["claude", "codex", "leader"] {
        h.file(&format!("{name}.sent"), "");
    }
    let question = "@codex 远端怎么办？";
    let old = &first["conclusion"];
    let previous = json!({"round":1,"question":null,"first_n":1,"started_at":first["started_at"],
        "ended_at":first["ended_at"],"end_reason":"done","conclusion":old});
    let s = h.run(None, &["ask", first["id"].as_str().unwrap(), question], 0);
    assert_eq!(s["phase"], "discussing");
    assert_eq!(s["started_at"], first["started_at"]);
    assert_eq!(s["round"], 2);
    assert_eq!(s["conclusion"], *old);
    assert!(s["draft"].is_null() && s["ended_at"].is_null() && s["end_reason"].is_null());
    assert_eq!(s["turns"], 2);
    assert_eq!(s["minutes"], 10);
    assert_eq!(s["members"][1]["turns_left"], 2);
    assert_eq!(s["last_n"], 5);
    assert_eq!(s["messages"][4]["role"], "user");
    assert_eq!(s["messages"][4]["text"], question);
    let mut current = json!({"round":2,"question":question,"first_n":5,
        "started_at":s["round_started_at"],"ended_at":null,"end_reason":null,"conclusion":null});
    assert_eq!(s["rounds"], json!([previous, current]));
    let ls = h.run(None, &["ls"], 0);
    let summary = &ls["swarms"][0];
    assert_eq!(summary["round"], 2);
    assert_eq!(summary["round_started_at"], s["round_started_at"]);
    assert_eq!(summary["has_conclusion"], true);

    h.file("codex.state", "idle");
    let live = h.until(|_| !h.read("codex.sent").is_empty());
    assert_eq!(live["conclusion"], *old);
    assert!(h.read("codex.sent").contains(question));
    assert!(h.read("codex.sent").contains("原结论"));
    h.run(Some(&s["members"][1]), &["say", "也支持远端"], 0);
    h.run(None, &["tell", "@组长 收场吧"], 0);
    let revised = DRAFT.replace("甲", "追问远端，补充支持远端");
    let end = finish_round(&h, &revised);
    assert!(h.read("leader.sent").contains("原结论"));
    assert!(h.read("claude.sent").contains(question));
    assert_eq!(end["conclusion"], revised);
    assert_eq!(end["end_reason"], "done");
    current["ended_at"] = end["ended_at"].clone();
    current["end_reason"] = json!("done");
    current["conclusion"] = json!(revised);
    assert_eq!(end["rounds"], json!([previous, current]));
}

#[test]
fn stopped_follow_up_reports_the_old_conclusion() {
    let h = Home::new();
    let first = completed(&h, None);
    h.run(None, &["ask", "再问一句"], 0);
    h.run(None, &["stop"], 0);
    let end = h.until(|r| r["postman"] == "exited");
    assert_eq!(end["conclusion"], first["conclusion"]);
    assert_eq!(end["end_reason"], "done");
    assert_eq!(end["rounds"][1]["end_reason"], "stopped");
    assert_eq!(end["rounds"][1]["ended_at"], end["ended_at"]);
    assert!(end["rounds"][1]["conclusion"].is_null());
    let out = h.command(None).arg("watch").output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("这次追问没谈成，下面是上一份结论\n## 答案\n原结论"));
}

#[test]
fn too_few_original_members_leaves_the_room_untouched() {
    let h = Home::new();
    let first = completed(&h, None);
    let dir = format!(".ranch/swarm/{}", first["id"].as_str().unwrap());
    let state = format!("{dir}/state.json");
    let board = format!("{dir}/board.jsonl");
    let before = (h.read(&state), h.read(&board));
    h.file("codex.instance", "replacement");
    let error = h.run(None, &["ask", "再问一句"], 4);
    assert!(error["message"].as_str().unwrap().contains("codex"));
    assert_eq!(before, (h.read(&state), h.read(&board)));
    assert_eq!(h.run(None, &["show"], 0), first);
}

#[test]
fn follow_up_starts_while_the_previous_notification_is_pending() {
    let h = Home::new();
    let opener = json!({"agent":"ranch/main","instance":"original"});
    h.file("main.instance", "original");
    h.file("main.state", "idle");
    h.file("main.refuse", "7");
    completed(&h, Some(&opener));
    h.until(|r| r["postman"] == "running" && !h.read("main.attempt").is_empty());
    h.file("main.state", "working");
    h.file("main.refuse", "");
    let start = Instant::now();
    let s = h.run(Some(&opener), &["ask", "还有呢？"], 0);
    assert!(start.elapsed() < Duration::from_secs(20));
    assert_eq!(s["messages"][4]["role"], "opener");
    assert_eq!(s["phase"], "discussing");
    h.file("claude.state", "idle");
    h.until(|_| h.read("claude.sent").contains("还有呢？"));
    assert!(h.read("main.sent").is_empty());
    h.run(None, &["stop"], 0);
    for count in 1..=2 {
        h.file("main.state", "idle");
        h.until(|_| h.read("main.sent").lines().count() >= count);
    }
    h.until(|r| r["postman"] == "exited");
}

#[test]
fn legacy_room_can_be_listed_viewed_and_asked() {
    let h = Home::new();
    let first = completed(&h, None);
    let path = format!(".ranch/swarm/{}/state.json", first["id"].as_str().unwrap());
    let mut old: Value = serde_json::from_str(&h.read(&path)).unwrap();
    for key in ["round", "first_n", "question", "followups"] {
        old.as_object_mut().unwrap().remove(key);
    }
    h.file(&path, &old.to_string());
    let ls = h.run(None, &["ls"], 0);
    assert_eq!(ls["swarms"][0]["round"], 1);
    assert_eq!(ls["swarms"][0]["round_started_at"], first["started_at"]);
    let show = h.run(None, &["show"], 0);
    assert_eq!(show["round"], 1);
    assert_eq!(show["rounds"][0]["conclusion"], first["conclusion"]);
    let asked = h.run(None, &["ask", "再问一句"], 0);
    assert_eq!(asked["round"], 2);
    assert_eq!(asked["rounds"][0], show["rounds"][0]);
    h.run(None, &["stop"], 0);
}

#[test]
fn roster_names_arguments_and_show() {
    let h = Home::new();
    let roster = json!({"members":[
        {"kind":"claude","model":"opus[1m]","effort":"high","count":2},
        {"kind":"codex","model":"custom","effort":"persistent"},
        {"kind":"claude","model":"sonnet"},
        {"kind":"agy","model":"Gemini (High)"},
        {"kind":"canter"},
        {"kind":"pi","model":"p/m","effort":"off"},
        {"kind":"omp","model":"o/m","effort":"auto"}],
        "leader":{"model":"opus[1m]","effort":"xhigh"}});
    h.file("roster.json", &roster.to_string());
    let out = h
        .command(None)
        .args(["start", "题目", "--roster", "-"])
        .stdin(fs::File::open(h.0.path().join("roster.json")).unwrap())
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let s = h.run(None, &["show"], 0);
    let ids = json!([
        "claude", "claude-2", "codex", "claude-3", "agy", "canter", "pi", "omp", "组长"
    ]);
    assert_eq!(h.run(None, &["ls"], 0)["swarms"][0]["members"], ids);
    let claude = json!([
        "claude",
        "--dangerously-skip-permissions",
        "--model",
        "opus[1m]",
        "--effort",
        "high"
    ]);
    let expected = json!([
        claude,
        claude,
        [
            "codex",
            "--yolo",
            "--disable",
            "memories",
            "-m",
            "custom",
            "-c",
            "model_reasoning_effort=\"persistent\""
        ],
        [
            "claude",
            "--dangerously-skip-permissions",
            "--model",
            "sonnet"
        ],
        [
            "agy",
            "--dangerously-skip-permissions",
            "--model",
            "Gemini (High)"
        ],
        ["canter", "--yolo"],
        ["pi", "--model", "p/m", "--thinking", "off"],
        [
            "omp",
            "--approval-mode",
            "yolo",
            "--model",
            "o/m",
            "--thinking",
            "auto"
        ],
        [
            "claude",
            "--dangerously-skip-permissions",
            "--model",
            "opus[1m]",
            "--effort",
            "xhigh"
        ]
    ]);
    for (i, argv) in expected.as_array().unwrap().iter().enumerate() {
        let m = &s["members"][i];
        let row = match i {
            0 => &roster["members"][0],
            8 => &roster["leader"],
            _ => &roster["members"][i - 1],
        };
        assert_eq!(m["id"], ids[i]);
        assert_eq!(m["kind"], argv[0]);
        for key in ["model", "effort"] {
            assert_eq!(m.get(key), Some(&row[key]));
        }
        let name = if i == 8 {
            "leader"
        } else {
            ids[i].as_str().unwrap()
        };
        let start: Vec<String> = serde_json::from_str(&h.read(&format!("{name}.start"))).unwrap();
        assert_eq!(
            start[1],
            format!("swarm/{}/{name}", s["id"].as_str().unwrap())
        );
        assert_eq!(m["agent"], start[1]);
        let split = start.iter().position(|arg| arg == "--").unwrap();
        assert_eq!(json!(start[split + 1..]), *argv);
    }
    h.run(None, &["stop"], 0);
    h.until(|r| r["postman"] == "exited");
}

#[test]
fn roster_errors_before_any_start() {
    let h = Home::new();
    for (bad, detail) in [
        (json!({"kind":"claude","typo":true}), "typo"),
        (json!({"kind":"canter","effort":"high"}), "canter"),
        (json!({"kind":"omp","count":30}), "30"),
    ] {
        h.file(
            "roster.json",
            &json!({"members":[{"kind":"codex"},bad]}).to_string(),
        );
        let err = h.run(None, &["start", "题目", "--roster", "roster.json"], 2);
        assert!(err["message"].as_str().unwrap().contains(detail), "{err}");
        assert!(
            !fs::read_dir(h.0.path()).unwrap().any(|f| f
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".start"))
        );
    }
}

#[test]
fn roster_mentions_match_whole_names() {
    let h = Home::new();
    let s = h.start("codex,claude:2");
    h.run(None, &["tell", "@claude-2请接话"], 0);
    for m in &s["members"].as_array().unwrap()[..3] {
        h.run(Some(m), &["say", "第一条"], 0);
        h.file(&format!("{}.state", m["id"].as_str().unwrap()), "idle");
    }
    h.until(|_| !h.read("claude-2.sent").is_empty());
    assert!(h.read("claude.sent").is_empty());
    h.run(None, &["tell", "@claude，轮到你了"], 0);
    h.run(Some(&s["members"][2]), &["say", "第二条"], 0);
    let r = h.until(|_| !h.read("claude.sent").is_empty());
    assert_eq!(r["messages"][5]["from"], "claude-2");
    assert!(h.read("codex.sent").is_empty());
    assert_eq!(h.read("claude-2.sent").lines().count(), 1);
    h.run(None, &["stop"], 0);
    h.until(|r| r["postman"] == "exited");
}

#[test]
fn roster_ten_members_allow_three_silences_and_coordinate_every_five() {
    let h = Home::new();
    let s = h.start("claude:10");
    let (leader, members) = s["members"].as_array().unwrap().split_last().unwrap();
    for (i, m) in members.iter().enumerate() {
        if i < 7 {
            h.run(Some(m), &["say", "证据"], 0);
        }
        h.file(&format!("{}.state", m["id"].as_str().unwrap()), "idle");
    }
    h.file("leader.state", "idle");
    let r = h.until(|_| !h.read("leader.sent").is_empty());
    assert_eq!(r["phase"], "discussing");
    h.run(Some(leader), &["say", "继续"], 0);
    h.file("leader.state", "idle");
    let log = |m: &Value| format!("{}.sent", m["id"].as_str().unwrap());
    let next = || members.iter().find(|m| !h.read(&log(m)).is_empty());
    for _ in 0..5 {
        h.until(|_| next().is_some() || h.read("leader.sent").lines().count() > 1);
        assert_eq!(h.read("leader.sent").lines().count(), 1);
        let m = next().unwrap();
        h.file(&log(m), "");
        h.run(Some(m), &["say", "补充"], 0);
    }
    h.until(|_| h.read("leader.sent").lines().count() == 2);
    h.run(None, &["stop"], 0);
    h.until(|r| r["postman"] == "exited");
}

#[test]
fn roster_bad_ask_and_unsuccessful_follow_up_notification() {
    let h = Home::new();
    let opener = json!({"agent":"ranch/main","instance":"original"});
    h.file("main.instance", "original");
    h.file("main.state", "idle");
    let first = completed(&h, Some(&opener));
    let id = first["id"].as_str().unwrap();
    h.until(|r| r["postman"] == "exited");
    for args in [
        &["ask", "--help"][..],
        &["ask", id],
        &["ask", id, "--turns"],
    ] {
        h.run(None, args, 2);
    }
    assert_eq!(h.run(None, &["show"], 0)["round"], 1);
    assert!(
        h.read("main.sent")
            .contains(&format!("swarm {id} 已结束，请用"))
    );
    h.run(None, &["ask", id, "再问一句"], 0);
    h.run(None, &["stop"], 0);
    h.file("main.state", "idle");
    h.until(|r| r["postman"] == "exited");
    let sent = h.read("main.sent");
    assert!(
        sent.contains("第 2 轮追问已结束") && sent.contains("这次没谈成，结论仍是上一份"),
        "{sent}"
    );
}
