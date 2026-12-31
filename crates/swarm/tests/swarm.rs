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
