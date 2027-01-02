use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::OnceLock,
};
use tempfile::TempDir;

struct Build {
    home: TempDir,
    id: String,
}

impl Build {
    fn new() -> Self {
        static BIN: OnceLock<TempDir> = OnceLock::new();
        let bin = BIN.get_or_init(|| {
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
        let home = tempfile::tempdir().unwrap();
        symlink(bin.path().join("corral"), home.path().join("corral")).unwrap();
        let b = Self {
            home,
            id: String::new(),
        };
        b.git("", &["init", "-b", "main", "repo"]);
        fs::write(b.path("repo/base"), "base\n").unwrap();
        b.git("repo", &["add", "base"]);
        b.git("repo", &["commit", "-m", "base"]);
        b.git("repo", &["worktree", "add", "-b", "result", "../out"]);
        fs::write(b.path("task.md"), "# 分工\n按份写").unwrap();
        b
    }

    fn path(&self, name: &str) -> PathBuf {
        self.home.path().join(name)
    }

    fn command(&self, program: &Path) -> Command {
        let mut cmd = Command::new(program);
        cmd.env_clear()
            .current_dir(self.home.path())
            .env("HOME", self.home.path())
            .env("CORRAL_HOME", self.home.path())
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.home.path().display()),
            )
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.org")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.org");
        cmd
    }

    fn git(&self, dir: &str, args: &[&str]) -> String {
        let out = self
            .command(Path::new("git"))
            .current_dir(self.path(dir))
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?} {out:?}");
        String::from_utf8(out.stdout).unwrap()
    }

    fn invoke(&self, actor: &str, args: &[&str], input: &str) -> std::process::Output {
        let exe = std::env::current_exe().unwrap();
        let mut cmd = self.command(&exe.parent().unwrap().parent().unwrap().join("ranch"));
        if actor == "main" {
            cmd.env("CORRAL_NAME", "lab/main")
                .env("CORRAL_INSTANCE", "i-main");
        } else if !actor.is_empty() {
            cmd.env("CORRAL_NAME", format!("swarm/{}/{actor}", self.id))
                .env("CORRAL_INSTANCE", format!("i-{actor}"));
        }
        let mut p = cmd
            .arg("swarm")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        p.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        p.wait_with_output().unwrap()
    }

    fn run(&self, actor: &str, args: &[&str], input: &str, code: i32) -> Value {
        let out = self.invoke(actor, args, input);
        assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn open(&mut self, actor: &str, flags: &[&str]) -> Value {
        let mut args = vec!["build", "--task-file", "task.md", "--cwd", "out"];
        args.extend(flags);
        let r = self.run(actor, &args, "", 0);
        self.id = r["id"].as_str().unwrap().into();
        r
    }

    fn propose(&self, plan: Value) {
        self.run("leader", &["split", "-"], &plan.to_string(), 0);
    }

    fn approve(&self, n: &str) {
        self.run("", &["approve", &self.id, n], "", 0);
    }

    fn start(&self, plan: Value) {
        self.propose(plan);
        self.approve("1");
        self.until(|r| r["parts"][0]["state"] == "working");
    }

    fn add(&self, plan: Value) {
        self.run("leader", &["add", "-"], &plan.to_string(), 0);
    }
}

const REPORT: &str = "做了本份，相关检查通过，没有遗漏";
const CONCLUSION: &str =
    "## 做成了什么\n收齐\n## 怎么验证的\n查文件\n## 没做的和拿主意的\n无\n## 各份\n见说明";

fn split() -> Value {
    json!({"text":"甲先做",
    "members":[{"kind":"pi","id":"pi"},{"kind":"codex","id":"codex"},{"kind":"codex","id":"codex-2"}],
    "parts":[
        {"title":"甲","member":"pi","files_hint":["base"]},
        {"title":"乙","member":"codex","after":[1]},
        {"title":"丙","member":"codex-2","after":[1]}
    ]})
}

impl Build {
    fn until(&self, done: impl Fn(&Value) -> bool) -> Value {
        let start = std::time::Instant::now();
        loop {
            let r = self.run("", &["show", &self.id], "", 0);
            if done(&r) {
                return r;
            }
            assert!(start.elapsed() < std::time::Duration::from_secs(30), "{r}");
            std::thread::sleep(std::time::Duration::from_millis(80));
        }
    }

    fn lead(&self, args: &[&str]) {
        self.run(
            "leader",
            args,
            if args == ["conclude"] { CONCLUSION } else { "" },
            0,
        );
    }

    fn commit(&self, dir: &str, name: &str, content: &str) {
        fs::write(self.path(dir).join(name), content).unwrap();
        self.git(dir, &["add", name]);
        self.git(dir, &["commit", "-m", name]);
    }

    fn close(&self) -> Value {
        self.until(|r| r["postman"] != "running");
        self.run("", &["close", &self.id], "", 0)
    }

    fn with_opener(leader_state: &str) -> Self {
        let mut b = Self::new();
        fs::write(b.path("leader.state"), leader_state).unwrap();
        fs::write(b.path("main.instance"), "i-main").unwrap();
        fs::write(b.path("main.state"), "idle").unwrap();
        b.open("main", &[]);
        b
    }

    fn sent(&self, actor: &str) -> String {
        fs::read_to_string(self.path(&format!("{actor}.sent"))).unwrap_or_default()
    }

    // Move this fixture's awake-clock origins back, then wait for a postman tick.
    fn advance(&self, seconds: u64) {
        let dir = self.path(".ranch/swarm").join(&self.id);
        let lock = fs::File::open(dir.join("write.lock")).unwrap();
        lock.lock().unwrap();
        let path = dir.join("build2.json");
        let mut state: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let elapsed = state["elapsed"].as_u64().unwrap() + seconds;
        state["started_tick"] = json!(state["started_tick"].as_f64().unwrap() - seconds as f64);
        if let Some(t) = state["build"]["leader_wait"]["waiting_since"].as_f64() {
            state["build"]["leader_wait"]["waiting_since"] = json!(t - seconds as f64);
        }
        for member in state["members"].as_array_mut().unwrap() {
            for field in ["idle_since", "started_tick"] {
                if let Some(t) = member[field].as_f64() {
                    member[field] = json!(t - seconds as f64);
                }
            }
        }
        let tmp = tempfile::NamedTempFile::new_in(dir).unwrap();
        serde_json::to_writer(tmp.as_file(), &state).unwrap();
        let written = tmp.persist(&path).unwrap();
        drop(lock);
        self.until(|r| {
            use std::os::unix::fs::MetadataExt;
            if r["phase"] == "planning" {
                fs::metadata(&path).unwrap().ino() != written.metadata().unwrap().ino()
            } else {
                r["elapsed"].as_u64().unwrap() >= elapsed
            }
        });
    }

    fn leader_idle_minute(&self) {
        fs::write(self.path("leader.state"), "idle").unwrap();
        self.until(|r| r["members"][0]["state"] == "waiting");
        self.advance(61);
    }

    fn two_writers() -> Self {
        let b = Self::with_opener("idle");
        b.start(json!({"text":"两件一起做",
            "members":[{"kind":"pi","id":"pi"},{"kind":"codex","id":"codex"}],
            "parts":[{"title":"甲","member":"pi"},{"title":"乙","member":"codex"}]}));
        b.until(|r| {
            r["parts"][1]["state"] == "working"
                && r["members"][0]["state"] == "thinking"
                && b.sent("leader").contains("同意")
        });
        b
    }
}

#[test]
fn r98b_claim_race_holds_through_submission_then_requires_merging_result() {
    let b = Build::two_writers();
    let writers = [("pi", "out.pi", "1"), ("codex", "out.codex", "2")];
    let [a, c] = std::thread::scope(|scope| {
        let a = scope.spawn(|| b.invoke("pi", &["claim", "pi", "base"], ""));
        let c = b.invoke("codex", &["claim", "codex", "base"], "");
        [a.join().unwrap(), c]
    });
    let (first, second) = match (a.status.code(), c.status.code()) {
        (Some(0), Some(4)) => (0, 1),
        (Some(4), Some(0)) => (1, 0),
        _ => panic!("{a:?} {c:?}"),
    };
    let (owner, dir, n) = writers[first];
    let (other, next, m) = writers[second];
    let s = b.run("", &["show"], "", 0);
    assert_eq!(s["parts"][first]["files"].as_array().unwrap().len(), 2);
    assert_eq!(s["parts"][second]["files"], json!([]));
    assert_eq!(s["parts"][second]["waiting_for"], json!([owner]));
    b.run(owner, &["claim", "base"], "", 0);
    b.commit(dir, "base", "first");
    b.run(owner, &["done", REPORT], "", 0);
    let err = b.run(other, &["claim", "base"], "", 4);
    let why = err["message"].as_str().unwrap();
    assert!(why.contains("base") && why.contains(owner) && why.contains(n) && why.contains("已交"));
    fs::write(b.path(&format!("{other}.state")), "idle").unwrap();
    b.lead(&["take", n]);
    let s = b.until(|_| b.sent(other).contains("base") && b.sent(other).contains("合入"));
    assert_eq!(s["parts"][first]["files"], json!([]));
    let stale = b.run(other, &["claim", "base"], "", 4);
    assert!(stale["message"].as_str().unwrap().contains("result"));
    b.git(next, &["merge", "--no-edit", "result"]);
    b.run(other, &["claim", "base"], "", 0);
    b.commit(next, "base", "second");
    b.run(other, &["done", REPORT], "", 0);
    b.lead(&["take", m]);
    assert_eq!(b.git("out", &["show", "HEAD:base"]), "second");
    b.lead(&["conclude"]);
    b.close();
}

#[test]
fn r98b_done_claims_both_rename_paths_and_preserves_blocked_commit() {
    let b = Build::two_writers();
    b.git("out.pi", &["mv", "base", "renamed"]);
    b.commit("out.pi", "extra", "only pi");
    b.run("pi", &["done", REPORT], "", 0);
    b.commit("out.codex", "base", "second");
    let tip = b.git("out.codex", &["rev-parse", "HEAD"]);
    let err = b.run("codex", &["done", REPORT], "", 4);
    assert!(err["message"].as_str().unwrap().contains("pi"));
    assert_eq!(b.git("out.codex", &["rev-parse", "HEAD"]), tip);
    let s = b.run("", &["show"], "", 0);
    assert_eq!(s["parts"][0]["files"], json!(["base", "extra", "renamed"]));
    assert_eq!(s["parts"][1]["waiting_for"], json!(["pi"]));
    b.lead(&["take", "1"]);
    b.git("out.codex", &["merge", "--no-edit", "result"]);
    b.run("codex", &["done", REPORT], "", 0);
    let s = b.run("", &["show"], "", 0);
    assert_eq!(s["parts"][1]["files"], json!(["renamed"]));
    assert_eq!(s["parts"][1]["waiting_for"], json!([]));
    b.lead(&["take", "2"]);
    assert_eq!(b.git("out", &["show", "HEAD:renamed"]), "second");
    b.lead(&["conclude"]);
    b.close();
}

#[test]
fn r98b_only_unused_files_can_be_released_until_drop_or_dismissal() {
    let b = Build::two_writers();
    b.run("pi", &["claim", "new", "base"], "", 0);
    b.run("pi", &["release", "base"], "", 0);
    b.run("codex", &["claim", "base"], "", 0);
    fs::write(b.path("out.pi/new"), "draft").unwrap();
    b.run("pi", &["release", "new"], "", 4);
    b.commit("out.pi", "new", "first");
    b.run("pi", &["release", "new"], "", 4);
    b.run("pi", &["done", REPORT], "", 0);
    b.lead(&["back", "1", "请补检查"]);
    b.run("codex", &["claim", "new"], "", 4);
    b.lead(&["drop", "1", "暂缓"]);
    b.run("codex", &["claim", "new"], "", 0);
    b.lead(&["dismiss", "codex", "换人"]);
    let s = b.run("", &["show"], "", 0);
    assert_eq!(s["parts"][0]["files"], json!([]));
    assert_eq!(s["parts"][1]["files"], json!([]));
    assert!(s["parts"][1]["member"].is_null());
    b.run("", &["stop"], "", 0);
    b.close();
}

#[test]
fn r98b_claiming_another_file_preserves_waits_and_cycle_detection() {
    let b = Build::two_writers();
    b.run("codex", &["claim", "a.rs", "c.rs"], "", 0);
    b.run("pi", &["claim", "a.rs"], "", 4);
    b.run("pi", &["claim", "b.rs"], "", 0);
    fs::write(b.path("pi.state"), "idle").unwrap();
    b.until(|s| s["members"][1]["state"] == "waiting");
    b.advance(61);
    b.advance(61);
    let s = b.run("", &["show"], "", 0);
    assert!(b.sent("pi").is_empty(), "{}", b.sent("pi"));
    assert_eq!(s["parts"][0]["state"], "working");
    assert_eq!(s["parts"][0]["waiting_for"], json!(["codex"]));

    b.run("pi", &["claim", "c.rs"], "", 4);
    b.run("codex", &["claim", "b.rs"], "", 4);
    fs::write(b.path("leader.state"), "idle").unwrap();
    b.until(|_| b.sent("leader").contains("文件互等"));
    let note = b.sent("leader");
    assert!(note.contains("a.rs") && note.contains("b.rs") && note.contains("c.rs"));
    b.run("codex", &["release", "a.rs"], "", 0);
    let s = b.until(|_| b.sent("pi").contains("a.rs"));
    assert_eq!(s["parts"][0]["waiting_for"], json!(["codex"]));
    b.run("", &["stop"], "", 0);
    b.close();
}

#[test]
fn r98b_cycle_alerts_leader_once_then_reminds_only_the_leader() {
    let b = Build::two_writers();
    b.run("pi", &["claim", "one.rs"], "", 0);
    b.run("codex", &["claim", "two.rs"], "", 0);
    b.run("pi", &["claim", "two.rs"], "", 4);
    b.run("codex", &["claim", "one.rs"], "", 4);
    b.run("codex", &["claim", "one.rs"], "", 4);
    fs::write(b.path("leader.state"), "idle").unwrap();
    b.until(|s| s["members"][0]["state"] == "thinking" && b.sent("leader").contains("one.rs"));
    let alert = b.sent("leader");
    assert!(alert.contains("pi") && alert.contains("codex") && alert.contains("two.rs"));
    b.leader_idle_minute();
    b.advance(2);
    assert_eq!(b.sent("leader"), alert);
    fs::write(b.path("pi.state"), "idle").unwrap();
    b.until(|s| s["members"][1]["state"] == "waiting");
    b.advance(61);
    b.advance(2);
    assert_eq!(b.sent("leader"), alert);
    fs::write(b.path("codex.state"), "idle").unwrap();
    b.until(|s| s["members"][2]["state"] == "waiting");
    b.advance(601);
    b.until(|s| s["members"][0]["state"] == "thinking" && b.sent("leader") != alert);
    b.advance(61);
    let s = b.run("", &["show"], "", 0);
    for (i, id) in ["pi", "codex"].iter().enumerate() {
        assert!(b.sent(id).is_empty());
        assert_eq!(s["parts"][i]["state"], "working");
    }
    assert_eq!(s["parts"][0]["waiting_for"], json!(["codex"]));
    assert_eq!(s["parts"][1]["waiting_for"], json!(["pi"]));
    b.run("pi", &["release", "one.rs"], "", 0);
    b.until(|_| b.sent("codex").contains("one.rs"));
    b.run("", &["stop"], "", 0);
    b.close();
}

#[test]
fn r98b_recovered_busy_writer_does_not_trigger_leader_reminders() {
    let b = Build::with_opener("idle");
    b.start(json!({"text":"顺着做","members":[{"kind":"pi","id":"pi"}],
        "parts":[{"title":"甲","member":"pi"},{"title":"乙","member":"pi"}]}));
    b.until(|_| b.sent("leader").contains("同意"));
    fs::write(b.path("pi.state"), "blocked").unwrap();
    b.until(|s| s["members"][1]["state"] == "needs_you");
    b.lead(&["drop", "1", "不需要了"]);
    fs::write(b.path("leader.state"), "idle").unwrap();
    b.until(|s| {
        s["members"][0]["state"] == "thinking" && b.sent("leader").contains("卡在确认框上")
    });
    fs::write(b.path("pi.state"), "working").unwrap();
    b.until(|s| s["members"][1]["state"] == "thinking");
    b.leader_idle_minute();
    b.advance(2);
    let s = b.run("", &["show"], "", 0);
    assert_eq!(s["parts"][1]["problem"], "卡在确认框上");
    assert_eq!(b.sent("leader").matches("卡在确认框上").count(), 1);
    b.run("", &["stop"], "", 0);
    b.close();
}

#[test]
fn r98b_stuck_part_reminds_leader_twice_with_reason() {
    let b = Build::with_opener("idle");
    b.start(split());
    b.until(|_| b.sent("leader").contains("同意"));
    fs::write(b.path("pi.failure"), r#"{"message":"额度用完"}"#).unwrap();
    fs::write(b.path("leader.state"), "idle").unwrap();
    b.until(|r| {
        r["parts"][0]["state"] == "stuck"
            && r["members"][0]["state"] == "thinking"
            && b.sent("leader").contains("额度用完")
    });
    for n in 2..=3 {
        b.leader_idle_minute();
        b.advance(2);
        assert_eq!(b.sent("leader").matches("额度用完").count(), n);
    }
    b.leader_idle_minute();
    b.until(|r| r["members"][0]["state"] == "stuck" && b.sent("main").contains("已提醒组长两次"));
    fs::write(b.path("main.state"), "idle").unwrap();

    b.add(json!({"text":"另有一件能开工","parts":[{"title":"丁"}]}));
    b.leader_idle_minute();
    b.until(|_| b.sent("leader").matches("额度用完").count() == 4);
    let sent = b.sent("leader");
    let reminder = sent.lines().last().unwrap();
    assert!(
        reminder.contains("额度用完") && reminder.contains("第 4 件还没人做"),
        "{reminder}"
    );
    b.run("", &["stop"], "", 0);
    b.close();
}

#[test]
fn leader_retries_the_current_job_and_alerts_the_opener_once_per_stall() {
    let b = Build::with_opener("working");
    for n in 1..=2 {
        b.leader_idle_minute();
        b.until(|r| r["members"][0]["state"] == "thinking");
        assert_eq!(b.sent("leader").matches("ranch swarm split").count(), n);
    }
    b.leader_idle_minute();
    b.until(|r| r["members"][0]["state"] == "stuck" && b.sent("main").contains("组长"));
    fs::write(b.path("main.state"), "idle").unwrap();
    b.advance(61);
    assert_eq!(b.sent("main").lines().count(), 1);
    assert_eq!(b.sent("leader").lines().count(), 2);
    b.lead(&["say", "继续核对"]);
    b.leader_idle_minute();
    b.until(|_| b.sent("leader").matches("ranch swarm split").count() == 3);
    b.lead(&["consult", "要改范围吗？"]);
    b.leader_idle_minute();
    b.until(|_| b.sent("main").contains("要改范围吗"));
    assert_eq!(b.sent("leader").lines().count(), 3);
    b.run("", &["answer", "1", "不用"], "", 0);
    b.until(|_| b.sent("leader").contains("不用"));
    b.start(split());
    fs::write(b.path("leader.state"), "idle").unwrap();
    b.until(|r| r["members"][0]["state"] == "thinking" && b.sent("leader").contains("同意"));
    b.commit("out.pi", "base", "first");
    b.run("pi", &["done", "-"], REPORT, 0);
    fs::write(b.path("leader.state"), "idle").unwrap();
    b.until(|r| r["members"][0]["state"] == "thinking" && b.sent("leader").contains("take 1"));
    b.lead(&["say", "@pi 跑了哪些测试？"]);
    b.leader_idle_minute();
    b.advance(30);
    assert_eq!(b.sent("leader").matches("take 1").count(), 1);
    b.run("pi", &["say", "@组长 跑过单测"], "", 0);
    b.until(|r| r["members"][0]["state"] == "thinking" && b.sent("leader").contains("跑过单测"));
    fs::write(b.path("leader.state"), "idle").unwrap();
    b.until(|r| r["members"][0]["state"] == "waiting");
    b.advance(30);
    assert_eq!(b.sent("leader").matches("take 1").count(), 1);
    b.advance(31);
    b.until(|r| {
        r["members"][0]["state"] == "thinking" && b.sent("leader").matches("take 1").count() == 2
    });
    b.lead(&["say", "@pi 还有其他检查吗？"]);
    b.leader_idle_minute();
    b.advance(540);
    b.advance(30);
    assert_eq!(b.sent("leader").matches("take 1").count(), 2);
    b.advance(31);
    b.until(|_| b.sent("leader").matches("take 1").count() == 3);
    b.lead(&["take", "1"]);
    for n in [2, 3] {
        b.lead(&["drop", &n.to_string(), "取消"]);
    }
    fs::write(b.path("leader.state"), "idle").unwrap();
    b.until(|r| r["members"][0]["state"] == "thinking" && b.sent("leader").contains("conclude"));
    b.leader_idle_minute();
    b.until(|_| b.sent("leader").matches("conclude").count() == 2);
    fs::write(b.path("main.state"), "idle").unwrap();
    fs::write(b.path("leader.failure"), r#"{"message":"额度用完"}"#).unwrap();
    b.until(|r| r["members"][0]["state"] == "stuck" && b.sent("main").contains("额度用完"));
    fs::write(b.path("main.state"), "idle").unwrap();
    b.advance(61);
    assert_eq!(b.sent("main").matches("额度用完").count(), 1);
    fs::remove_file(b.path("leader.failure")).unwrap();
    b.until(|r| {
        r["phase"] == "finishing"
            && r["members"][0]["state"] == "thinking"
            && r["members"][0]["problem"].is_null()
    });
    b.lead(&["conclude"]);
    b.close();
}

#[test]
fn starting_alerts_once_per_agent_from_its_own_launch() {
    let b = Build::with_opener("starting");
    let problem = "还没启动好，请检查信任框";
    b.advance(31);
    let s = b.run("", &["show"], "", 0);
    assert_eq!(s["members"][0]["state"], "needs_you");
    assert_eq!(s["members"][0]["problem"], problem);
    b.until(|_| b.sent("main").contains("组长"));
    fs::write(b.path("main.state"), "idle").unwrap();
    b.advance(31);
    fs::write(b.path("leader.state"), "working").unwrap();
    fs::write(b.path("pi.state"), "starting").unwrap();
    b.start(split());
    b.advance(2);
    let s = b.run("", &["show"], "", 0);
    assert_eq!(s["members"][0]["state"], "thinking");
    assert!(s["members"][0]["problem"].is_null());
    assert_eq!(s["members"][1]["state"], "thinking");
    assert_eq!(b.sent("main").lines().count(), 1);
    b.advance(30);
    let s = b.until(|r| r["members"][1]["state"] == "needs_you" && b.sent("main").contains("pi"));
    assert_eq!(s["members"][1]["problem"], problem);
    fs::write(b.path("main.state"), "idle").unwrap();
    b.advance(31);
    fs::write(b.path("pi.state"), "working").unwrap();
    b.until(|r| r["members"][1]["state"] == "thinking" && r["members"][1]["problem"].is_null());
    assert_eq!(b.sent("main").matches(problem).count(), 2);
    b.run("", &["stop"], "", 0);
    b.close();
}

#[test]
fn only_user_approval_of_the_latest_split_starts_workers_and_clock() {
    let b = Build::with_opener("working");
    let before = b.git("repo", &["worktree", "list", "--porcelain"]);
    let initial = b.run("", &["show"], "", 0);
    assert_eq!(initial["phase"], "planning");
    assert_eq!(initial["members"].as_array().unwrap().len(), 1);
    assert!(initial["ask"].is_null());
    assert!(b.path("leader.start").exists());
    let mut cycle = split();
    cycle["parts"][0]["after"] = json!([2]);
    let err = b.run("leader", &["split", "-"], &cycle.to_string(), 2);
    assert!(err["message"].as_str().unwrap().contains('环'));
    b.propose(split());
    b.run("", &["reject", &b.id, "1", "请重拆"], "", 0);
    b.propose(split());
    b.propose(split());
    for actor in ["main", "leader"] {
        b.run(actor, &["approve", &b.id, "3"], "", 4);
        b.run(actor, &["reject", &b.id, "3", "不同意"], "", 4);
        b.run(actor, &["limit", &b.id, "--agents", "5"], "", 4);
    }
    b.run("", &["approve", &b.id, "2"], "", 4);
    b.run("", &["reject", &b.id, "1", "旧版"], "", 4);
    b.advance(4000);
    let s = b.run("", &["show"], "", 0);
    assert_eq!(s["ask"], json!({"kind":"plan","n":3,"text":"甲先做"}));
    assert_eq!(s["elapsed"], 0);
    assert_eq!(s["agents_now"], 0);
    assert_eq!(s["parts"][1]["waiting_for"], json!([]));
    assert_eq!(s["parts"][1]["after"], json!([1]));
    for m in &s["members"].as_array().unwrap()[1..] {
        assert_eq!(m["instance"], "");
        assert!(m["worktree"].is_null());
        assert!(
            !b.path(&format!("{}.start", m["id"].as_str().unwrap()))
                .exists()
        );
    }
    assert_eq!(before, b.git("repo", &["worktree", "list", "--porcelain"]));
    b.approve("3");
    let s = b.until(|r| r["parts"][0]["state"] == "working");
    assert_eq!(s["agents_now"], 3);
    assert!(s["elapsed"].as_u64().unwrap() < 30);
    assert!(s["ask"].is_null());
    b.advance(5);
    b.run("", &["stop"], "", 0);
    b.close();
}

#[test]
fn ls_skips_builds_from_the_other_format() {
    let mut b = Build::new();
    b.open("", &[]);
    let root = b.path(".ranch/swarm");
    let old = root.join("261231-99");
    fs::create_dir(&old).unwrap();
    fs::write(old.join("build.json"), r#"{"phase":"checking"}"#).unwrap();
    let ls = b.run("", &["ls"], "", 0);
    assert_eq!(ls["swarms"].as_array().unwrap().len(), 1);
    assert_eq!(ls["swarms"][0]["id"], b.id);
    assert!(root.join(&b.id).join("build2.json").is_file());
    assert!(!root.join(&b.id).join("build.json").exists());
    b.start(split());
    b.run("", &["stop"], "", 0);
    b.until(|r| r["postman"] != "running");
    let path = root.join(&b.id).join("build2.json");
    let mut state: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for part in state["build"]["parts"].as_array_mut().unwrap() {
        part.as_object_mut().unwrap().remove("runs");
    }
    fs::write(path, state.to_string()).unwrap();
    let s = b.run("", &["show"], "", 0);
    assert_eq!(s["parts"][0]["runs"], json!([]));
    assert_eq!(b.run("", &["ls"], "", 0)["swarms"][0]["id"], b.id);
    b.close();
}

#[test]
fn leader_waits_for_dependencies_and_limit_decisions_but_still_reviews() {
    let mut b = Build::new();
    b.open("", &[]);
    b.start(
        json!({"text":"稍后再派","members":[{"kind":"pi","id":"pi"}],
        "parts":[{"title":"甲","member":"pi"},{"title":"乙","after":[1]}]}),
    );
    fs::write(b.path("leader.state"), "idle").unwrap();
    b.until(|s| s["members"][0]["state"] == "thinking" && b.sent("leader").contains("同意"));
    b.leader_idle_minute();
    b.advance(2);
    assert_eq!(b.sent("leader").lines().count(), 1);

    b.add(json!({"text":"还要一人","parts":[{"title":"丙"}]}));
    b.lead(&["request", "--agents", "5", "请加人"]);
    b.advance(2);
    b.advance(61);
    b.advance(2);
    assert_eq!(b.sent("leader").lines().count(), 1);
    b.commit("out.pi", "base", "first");
    b.run("pi", &["done", REPORT], "", 0);
    b.until(|s| s["members"][0]["state"] == "thinking" && b.sent("leader").contains("take 1"));
    b.leader_idle_minute();
    b.until(|_| b.sent("leader").matches("take 1").count() == 2);
    b.run("", &["stop"], "", 0);
    b.close();
}

#[test]
fn dropped_work_stays_on_old_branch_until_writer_and_inbox_are_idle() {
    let mut b = Build::new();
    b.open("", &[]);
    b.start(json!({"text":"顺着做","members":[{"kind":"pi","id":"pi"}],
        "parts":[{"title":"甲","member":"pi"},{"title":"乙","member":"pi"}]}));
    b.lead(&["drop", "1", "不用了"]);
    b.advance(2);
    assert_eq!(b.git("out.pi", &["branch", "--show-current"]), "result.1\n");
    b.commit("out.pi", "old", "late work");
    b.run("pi", &["done", REPORT], "", 4);

    // The drop notice wakes the idle writer. That poll cannot also switch branches.
    fs::write(b.path("pi.state"), "idle").unwrap();
    b.until(|_| b.sent("pi").contains("已放弃"));
    b.advance(2);
    assert_eq!(b.git("out.pi", &["branch", "--show-current"]), "result.1\n");
    fs::write(b.path("pi.state"), "idle").unwrap();
    b.until(|s| s["parts"][1]["state"] == "working");
    assert_eq!(b.git("out.pi", &["branch", "--show-current"]), "result.2\n");
    assert_eq!(b.git("out.pi", &["show", "result.1:old"]), "late work");
    assert_eq!(
        b.git("out.pi", &["rev-parse", "HEAD"]),
        b.git("out", &["rev-parse", "HEAD"])
    );
    assert!(!b.path("out.pi/old").exists());
    b.run("", &["stop"], "", 0);
    b.close();
}

#[test]
fn next_part_reports_a_stalled_writer_once_and_recovers() {
    let mut b = Build::new();
    b.open("", &[]);
    b.start(json!({"text":"顺着做","members":[{"kind":"pi","id":"pi"}],
        "parts":[{"title":"甲","member":"pi"},{"title":"乙","member":"pi"}]}));
    fs::write(b.path("leader.state"), "idle").unwrap();
    b.until(|_| b.sent("leader").contains("同意"));
    b.commit("out.pi", "base", "first");
    b.run("pi", &["done", REPORT], "", 0);
    fs::write(b.path("pi.failure"), r#"{"message":"额度用完"}"#).unwrap();
    b.until(|s| s["members"][1]["state"] == "stuck");
    b.lead(&["take", "1"]);
    fs::write(b.path("leader.state"), "idle").unwrap();
    let s = b
        .until(|s| s["parts"][1]["problem"] == "额度用完" && b.sent("leader").contains("额度用完"));
    assert_eq!(s["parts"][1]["state"], "waiting");
    assert!(s["parts"][1]["branch"].is_null());
    fs::write(b.path("leader.state"), "idle").unwrap();
    b.advance(2);
    b.advance(2);
    assert_eq!(b.sent("leader").matches("额度用完").count(), 1);
    b.advance(61);
    b.advance(2);
    assert_eq!(b.sent("leader").matches("额度用完").count(), 2);
    fs::write(b.path("leader.state"), "idle").unwrap();
    fs::write(b.path("pi.state"), "blocked").unwrap();
    fs::remove_file(b.path("pi.failure")).unwrap();
    b.until(|s| {
        s["parts"][1]["problem"] == "卡在确认框上" && b.sent("leader").contains("卡在确认框上")
    });
    assert_eq!(b.git("out.pi", &["branch", "--show-current"]), "result.1\n");
    fs::write(b.path("pi.state"), "idle").unwrap();
    let s = b.until(|s| s["parts"][1]["state"] == "working");
    assert!(s["parts"][1]["problem"].is_null());
    assert_eq!(s["parts"][1]["branch"], "result.2");
    b.run("", &["stop"], "", 0);
    b.close();
}

#[test]
fn one_writer_switches_cleanly_from_latest_result_after_a_drop() {
    let mut b = Build::new();
    b.open("", &[]);
    fs::write(b.path("pi.input_age"), "29").unwrap();
    fs::write(b.path("pi.steer"), "yes").unwrap();
    b.start(json!({"text":"顺着做","members":[{"kind":"pi","id":"pi"}],
        "parts":[{"title":"甲","member":"pi"},{"title":"乙","member":"pi"},{"title":"丙","member":"pi"}]}));
    fs::write(b.path("leader.state"), "idle").unwrap();
    b.until(|_| b.sent("leader").contains("同意"));
    b.run("", &["tell", "@pi 留意第一件"], "", 0);
    b.advance(2);
    let s = b.run("", &["show"], "", 0);
    assert_eq!(s["members"][1]["state"], "thinking");
    assert!(s["members"][1]["problem"].is_null());
    assert!(!b.path("pi.attempt").exists());
    fs::write(b.path("pi.input_age"), "31").unwrap();
    b.until(|_| b.sent("pi").contains("留意第一件"));
    fs::remove_file(b.path("pi.steer")).unwrap();

    b.commit("out.pi", "base", "first");
    b.run("pi", &["done", REPORT], "", 0);
    let s = b.run("", &["show"], "", 0);
    assert_eq!(s["members"][1]["part"], 1);
    assert_eq!(s["parts"][1]["state"], "waiting");
    b.lead(&["take", "1"]);
    b.advance(2);
    assert_eq!(b.git("out.pi", &["branch", "--show-current"]), "result.1\n");
    fs::write(b.path("pi.input_age"), "29").unwrap();
    fs::write(b.path("pi.state"), "idle").unwrap();
    fs::write(b.path("leader.state"), "idle").unwrap();
    b.advance(2);
    b.advance(2);
    let s = b.run("", &["show"], "", 0);
    assert_eq!(s["members"][1]["state"], "waiting");
    assert!(s["members"][1]["problem"].is_null());
    assert_eq!(s["parts"][1]["state"], "waiting");
    assert!(s["parts"][1]["problem"].is_null());
    assert!(!b.sent("leader").contains("不能开工"));
    assert_eq!(b.git("out.pi", &["branch", "--show-current"]), "result.1\n");
    fs::write(b.path("pi.input_age"), "31").unwrap();
    let s = b.until(|r| r["parts"][1]["state"] == "working");
    assert_eq!(s["members"][1]["part"], 2);
    b.until(|_| b.sent("pi").contains("请做第 2 件"));
    assert_eq!(
        b.git("out.pi", &["rev-parse", "HEAD"]),
        b.git("out", &["rev-parse", "HEAD"])
    );
    b.run("leader", &["back", "1", "不能退"], "", 4);
    b.commit("out.pi", "bad", "discard");
    fs::write(b.path("out.pi/draft"), "in progress").unwrap();
    b.lead(&["drop", "2", "不需要了"]);
    fs::write(b.path("pi.state"), "idle").unwrap();
    b.until(|_| b.sent("pi").contains("已放弃"));
    fs::write(b.path("pi.state"), "idle").unwrap();
    b.until(|s| s["parts"][2]["problem"].is_string() && b.sent("pi").contains("没提交的改动"));
    assert_eq!(b.git("out.pi", &["branch", "--show-current"]), "result.2\n");
    assert_eq!(
        fs::read_to_string(b.path("out.pi/draft")).unwrap(),
        "in progress"
    );
    b.commit("out", "late", "latest");
    b.commit("out.pi", "draft", "keep");
    fs::write(b.path("pi.state"), "idle").unwrap();
    let s = b.until(|r| r["members"][1]["part"] == 3);
    assert_eq!(s["parts"][2]["branch"], "result.3");
    assert_eq!(
        b.git("out.pi", &["rev-parse", "HEAD"]),
        b.git("out", &["rev-parse", "HEAD"])
    );
    assert!(!b.path("out.pi/bad").exists());
    assert_eq!(b.git("out", &["show", "result.2:draft"]), "keep");
    assert_eq!(
        fs::read_to_string(b.path("pi.start"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    b.run("", &["stop"], "", 0);
    let kept = b.close();
    assert_eq!(kept["kept"]["branches"], json!([{"n":2,"name":"result.2"}]));
}

#[test]
fn departed_writer_leaves_code_for_a_replacement_and_dependents_wait() {
    let mut b = Build::new();
    b.open("", &[]);
    b.start(split());
    b.commit("out.pi", "old", "original");
    fs::write(b.path("out.pi/draft"), "keep").unwrap();
    fs::remove_file(b.path("pi.instance")).unwrap();
    let s = b.until(|s| s["members"][1]["state"] == "gone");
    assert_eq!(s["parts"][0]["state"], "waiting");
    assert!(s["parts"][0]["member"].is_null());
    assert!(
        s["parts"][0]["problem"]
            .as_str()
            .unwrap()
            .contains("result.1")
    );
    assert_eq!(s["parts"][1]["state"], "waiting");
    b.run("leader", &["drop", "1", "还不能放弃"], "", 4);
    b.add(json!({"text":"找人接手","members":[{"kind":"pi","id":"pi-2"}]}));
    b.lead(&["give", "1", "pi-2", "重写"]);
    let r = b.until(|s| s["parts"][0]["state"] == "working");
    assert_ne!(r["parts"][0]["branch"], "result.1");
    let prompt = fs::read_to_string(b.path("pi-2.start")).unwrap();
    assert!(prompt.contains("out.pi") && prompt.contains("result.1"));
    assert!(!b.path("out.pi-2/old").exists());
    fs::remove_file(b.path("pi-2.instance")).unwrap();
    let gone = b.until(|s| s["parts"][0]["member"].is_null());
    b.add(json!({"text":"再次接手","members":[{"kind":"pi","id":"pi-3"}]}));
    b.lead(&["give", "1", "pi-3", "继续"]);
    b.until(|s| s["parts"][0]["state"] == "working");
    let prompt = fs::read_to_string(b.path("pi-3.start")).unwrap();
    for (branch, dir) in [
        ("result.1", "out.pi"),
        (r["parts"][0]["branch"].as_str().unwrap(), "out.pi-2"),
    ] {
        let location = format!(
            "旧分支 {branch}，旧目录 {}。",
            b.path(dir).canonicalize().unwrap().display()
        );
        assert!(
            gone["parts"][0]["problem"]
                .as_str()
                .unwrap()
                .contains(&location)
        );
        assert!(prompt.contains(&location));
    }
    b.commit("out.pi-3", "base", "new");
    b.run("pi-3", &["done", REPORT], "", 0);
    b.lead(&["take", "1"]);
    let s = b.until(|s| s["parts"][1]["state"] == "working");
    let runs = s["parts"][0]["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    for (run, member) in runs.iter().zip(["pi", "pi-2"]) {
        assert_eq!(run["member"], member);
        assert_eq!(run["result"], "left");
        assert!(run["ended_at"].is_number());
        assert!(run["submitted_at"].is_null());
    }
    assert_eq!(runs[2]["member"], "pi-3");
    assert_eq!(runs[2]["result"], "collected");
    assert_eq!(b.git("out", &["show", "HEAD:base"]), "new");
    b.run("", &["stop", &format!("{}/codex", b.id)], "", 0);
    let s = b.run("", &["show"], "", 0);
    assert_eq!(s["members"][2]["state"], "dismissed");
    assert!(s["parts"][1]["member"].is_null());
    b.run("", &["stop"], "", 0);
    b.close();
    assert_eq!(b.git("repo", &["show", "result.1:old"]), "original");
    assert_eq!(fs::read_to_string(b.path("out.pi/draft")).unwrap(), "keep");
}

#[test]
fn limits_apply_to_the_whole_roster_and_only_block_new_people() {
    let mut b = Build::new();
    b.open("", &["--agents", "3"]);
    b.propose(split());
    b.run("", &["limit", &b.id, "--agents", "1"], "", 0);
    assert!(b.run("", &["show"], "", 0)["ask"].is_null());
    b.run("", &["approve", &b.id, "1"], "", 4);
    let err = b.run("leader", &["split", "-"], &split().to_string(), 4);
    assert!(err["message"].as_str().unwrap().contains("request"));
    assert!(!b.path("pi.start").exists());
    b.lead(&["request", "--agents", "3", "--minutes", "80", "要三个人"]);
    b.run("", &["limit", &b.id, "--agents", "3"], "", 0);
    assert_eq!(b.run("", &["show"], "", 0)["ask"]["kind"], "limit");
    b.run("", &["limit", &b.id, "--minutes", "80"], "", 0);
    assert!(b.run("", &["show"], "", 0)["ask"].is_null());
    b.propose(split());
    b.approve("3");
    b.until(|s| s["parts"][0]["state"] == "working");
    let extra = json!({"text":"加两个人","members":[{"id":"agy","kind":"agy"},{"id":"omp","kind":"omp"}],
        "parts":[{"title":"丁","member":"agy"},{"title":"戊","member":"omp"}]});
    b.lead(&["request", "--agents", "5", "要两个人"]);
    b.run("", &["limit", &b.id, "--agents", "4"], "", 0);
    b.run("leader", &["add", "-"], &extra.to_string(), 4);
    assert_eq!(b.run("", &["show"], "", 0)["agents_now"], 3);
    assert!(!b.path("agy.start").exists());
    b.run("", &["limit", &b.id, "--agents", "5"], "", 0);
    assert!(b.run("", &["show"], "", 0)["ask"].is_null());
    b.add(extra);
    b.until(|r| r["parts"][4]["state"] == "working");
    b.run("", &["limit", &b.id, "--agents", "2"], "", 0);
    let s = b.run("", &["ls"], "", 0);
    assert_eq!(s["swarms"][0]["agents_now"], 5);
    assert_eq!(s["swarms"][0]["agents"], 2);
    assert!(b.path("agy.instance").exists());
    let more = json!({"text":"再加","members":[{"kind":"pi","id":"pi-2"}]});
    b.run("leader", &["add", "-"], &more.to_string(), 4);
    b.lead(&["dismiss", "agy", "缩减人数"]);
    assert!(!b.path("agy.instance").exists());
    b.run("", &["stop"], "", 0);
    b.close();
}

#[test]
fn collected_parts_stay_collected_and_missing_parts_are_reported() {
    let b = Build::with_opener("working");
    b.start(split());
    for n in [2, 3] {
        b.lead(&["drop", &n.to_string(), "取消"]);
    }
    b.commit("out.pi", "base", "first");
    b.run("pi", &["done", "-"], REPORT, 0);
    b.lead(&["back", "1", "补检查"]);
    b.run("pi", &["done", "已补检查"], "", 0);
    b.lead(&["take", "1"]);
    b.run("leader", &["back", "1", "还要改"], "", 4);
    b.add(json!({"text":"另做修正","parts":[{"title":"修正","after":[1]}]}));
    let s = b.run("", &["show"], "", 0);
    assert_eq!(s["phase"], "building");
    assert!(s["parts"][3]["added_at"].is_string());
    b.lead(&["drop", "4", "暂不修"]);
    b.lead(&["conclude"]);
    let s = b.until(|r| r["postman"] == "exited");
    let first = s["conclusion"].as_str().unwrap().lines().next().unwrap();
    assert!(first.contains("未收进来的份：2、3、4"));
    assert_eq!(s["parts"][0]["state"], "collected");
    let runs = s["parts"][0]["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0]["ended_at"], runs[1]["started_at"]);
    for (run, result) in runs.iter().zip(["returned", "collected"]) {
        assert_eq!(run["member"], "pi");
        assert_eq!(run["result"], result);
        let submitted = run["submitted_at"].as_f64().unwrap();
        assert!(run["started_at"].as_f64().unwrap() <= submitted);
        assert!(submitted <= run["ended_at"].as_f64().unwrap());
    }
    assert!(b.sent("main").contains("没成的份：2、3、4"));
    let ls = b.run("", &["ls"], "", 0);
    assert_eq!(ls["swarms"][0]["collected"], 1);
    assert_eq!(ls["swarms"][0]["parts"], 1);
    assert_eq!(b.git("out", &["show", "HEAD:base"]), "first");
    b.close();
}

#[test]
fn dependents_start_together_from_collected_result() {
    let mut b = Build::new();
    let main = b.git("repo", &["rev-parse", "HEAD"]);
    b.open("", &[]);
    b.start(split());
    b.commit("out.pi", "base", "first");
    b.run("pi", &["done", "-"], REPORT, 0);
    fs::remove_file(b.path("pi.instance")).unwrap();
    let s = b.until(|s| s["members"][1]["state"] == "gone");
    assert_eq!(s["parts"][0]["state"], "submitted");
    for name in ["codex.start", "codex-2.start", "out.codex", "out.codex-2"] {
        assert!(!b.path(name).exists());
    }
    b.lead(&["take", "1"]);
    let s = b.until(|s| s["parts"][1]["state"] == "working" && s["parts"][2]["state"] == "working");
    assert_eq!(s["parts"][0]["state"], "collected");
    let first = b.git("out", &["rev-parse", "HEAD"]);
    for (dir, name, actor) in [("out.codex", "b", "codex"), ("out.codex-2", "c", "codex-2")] {
        assert_eq!(b.git(dir, &["rev-parse", "HEAD"]), first);
        b.commit(dir, name, name);
        b.run(actor, &["done", REPORT], "", 0);
    }
    let s = b.run("", &["show"], "", 0);
    for part in s["parts"].as_array().unwrap() {
        assert_eq!(part["report"], REPORT);
    }
    b.lead(&["take", "2"]);
    b.lead(&["take", "3"]);
    b.until(|s| s["phase"] == "finishing");
    b.lead(&["conclude"]);
    b.close();
    for (name, content) in [("base", "first"), ("b", "b"), ("c", "c")] {
        assert_eq!(b.git("repo", &["show", &format!("result:{name}")]), content);
    }
    assert_eq!(b.git("repo", &["rev-parse", "HEAD"]), main);
    assert_eq!(b.git("repo", &["status", "--porcelain"]), "");
    assert_eq!(b.git("repo", &["branch", "--list", "result.*"]), "");
    for name in ["pi", "codex", "codex-2"] {
        assert!(!b.path(&format!("out.{name}")).exists());
    }
}

#[test]
fn reject_dirty_allow_outside_changes_and_report_extra_repo_paths() {
    let mut b = Build::new();
    fs::write(b.path("repo/old"), "old").unwrap();
    b.open("", &[]);
    b.start(split());
    fs::write(b.path("repo/new"), "new").unwrap();
    b.commit("out.pi", "base", "first");
    fs::write(b.path("out.pi/dirty"), "draft").unwrap();
    for n in 1..=11 {
        fs::write(b.path(&format!("out.pi/extra{n:02}")), "draft").unwrap();
    }
    let dirty = b.run("pi", &["done", "-"], REPORT, 4);
    let message = dirty["message"].as_str().unwrap();
    assert!(message.contains("dirty"));
    assert!(message.contains("extra09") && !message.contains("extra10"));
    assert!(message.ends_with("等 12 个"));
    for n in 1..=11 {
        fs::remove_file(b.path(&format!("out.pi/extra{n:02}"))).unwrap();
    }
    fs::remove_file(b.path("out.pi/dirty")).unwrap();
    b.commit("out.pi", "outside", "x");
    b.run("pi", &["done", "-"], REPORT, 0);
    fs::write(b.path("out.pi/late"), "x").unwrap();
    let late = b.run("leader", &["take", "1"], "", 4);
    assert!(late["message"].as_str().unwrap().contains("late"));
    fs::remove_file(b.path("pi.instance")).unwrap();
    b.until(|r| r["members"][1]["state"] == "gone");
    b.lead(&["back", "1", "交活后又改了文件"]);
    let waiting = b.run("", &["show"], "", 0);
    assert_eq!(waiting["parts"][0]["state"], "waiting");
    assert!(
        waiting["parts"][0]["problem"]
            .as_str()
            .unwrap()
            .contains("原成员已退出")
    );
    b.run("", &["stop"], "", 0);
    let end = b.until(|r| r["phase"] == "ended");
    assert_eq!(end["parts"][0]["returns"], 0);
    assert_eq!(end["repo_changes"], json!(["new"]));
    b.close();
    for f in ["old", "new"] {
        assert_eq!(fs::read_to_string(b.path("repo").join(f)).unwrap(), f);
    }
}

#[test]
fn conflicts_are_free_and_third_manual_return_is_rejected() {
    let mut b = Build::new();
    let mut parts = split();
    parts["parts"][2]["after"] = json!([]);
    b.open("", &[]);
    b.start(parts);
    b.until(|s| s["parts"][2]["state"] == "working");
    b.commit("out.pi", "base", "first");
    b.commit("out", "base", "conflict");
    let baseline = b.git("out", &["rev-parse", "HEAD"]);
    for attempt in 0..=2 {
        b.run("pi", &["done", "-"], REPORT, 0);
        b.lead(&["take", "1"]);
        let r = b.run("", &["show"], "", 0);
        assert_eq!(r["parts"][0]["returns"], attempt);
        assert_eq!(r["parts"][0]["state"], "working");
        assert_eq!(b.git("out", &["rev-parse", "HEAD"]), baseline);
        assert_eq!(b.git("out", &["status", "--porcelain"]), "");
        b.run("pi", &["done", "-"], REPORT, 0);
        b.run(
            "leader",
            &["back", "1", "再改"],
            "",
            if attempt < 2 { 0 } else { 4 },
        );
    }
    let r = b.run("", &["show"], "", 0);
    assert_eq!(r["parts"][0]["state"], "submitted");
    assert_eq!(r["parts"][0]["returns"], 2);
    assert_eq!(r["parts"][1]["state"], "waiting");
    b.lead(&["drop", "2", "取消"]);
    b.lead(&["drop", "1", "不再修改"]);
    b.commit("out.codex-2", "c", "third");
    b.run("codex-2", &["done", "-"], REPORT, 0);
    b.lead(&["take", "3"]);
    b.lead(&["conclude"]);
    let r = b.until(|r| r["phase"] == "ended");
    assert_eq!(r["parts"][1]["state"], "dropped");
    assert!(
        r["conclusion"]
            .as_str()
            .unwrap()
            .starts_with("未收进来的份：1、2\n")
    );
    assert!(!b.path("codex.start").exists());
    assert!(!b.path("out.codex").exists());
    b.close();
    let s = b.run("", &["show", &b.id], "", 0);
    let runs = s["parts"][0]["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 6);
    assert_eq!(runs[0]["result"], "conflict");
    assert_eq!(runs[5]["result"], "dropped");
    assert_eq!(s["parts"][1]["runs"], json!([]));
    assert_eq!(b.git("repo", &["show", "result:c"]), "third");
    assert!(b.path("out.pi").exists());
}

#[test]
fn r101_user_stop_after_lost_postman_returns_before_delivery() {
    use std::io::{BufRead, BufReader};
    use std::time::{Duration, Instant};

    let mut b = Build::new();
    fs::write(b.path("main.instance"), "i-main").unwrap();
    let exe = std::env::current_exe().unwrap();
    let ranch = exe.parent().unwrap().parent().unwrap().join("ranch");
    let mut child = b
        .command(&ranch)
        .env("CORRAL_NAME", "lab/main")
        .env("CORRAL_INSTANCE", "i-main")
        .args(["swarm", "__build", "--task-file", "task.md", "--cwd", "out"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let opened: Value = serde_json::from_str(&line).unwrap();
    b.id = opened["id"].as_str().unwrap().into();
    child.kill().unwrap();
    child.wait().unwrap();
    b.until(|r| r["postman"] == "lost");
    let mut stop = b
        .command(&ranch)
        .args(["swarm", "stop", &b.id])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while stop.try_wait().unwrap().is_none() && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let returned = stop.try_wait().unwrap().is_some();
    let waiting = b.run("", &["show", &b.id], "", 0);
    assert!(b.sent("main").is_empty());
    fs::write(b.path("main.state"), "idle").unwrap();
    let output = stop.wait_with_output().unwrap();
    assert!(returned, "stop waited for the busy opener");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(waiting["end_reason"], "stopped");
    assert_eq!(waiting["notice"], json!({"state":"waiting","at":null}));
    assert_eq!(waiting["postman"], "running");
    let end = b.until(|r| r["postman"] == "exited");
    assert_eq!(end["notice"]["state"], "sent");
    assert!(end["notice"]["at"].is_number());
    assert_eq!(b.sent("main").lines().count(), 1);
    assert!(b.sent("main").contains("已结束，收进 0 份"));
}

#[test]
fn timeout_stop_and_lost_postman_preserve_uncollected_work() {
    use std::io::{BufRead, BufReader};
    for reason in ["timeout", "stopped", "lost"] {
        let mut b = Build::new();
        // Keep the postman as our own child so the lost case can kill exactly that process.
        let exe = std::env::current_exe().unwrap();
        let mut child = b
            .command(&exe.parent().unwrap().parent().unwrap().join("ranch"))
            .args(["swarm", "__build", "--task-file", "task.md", "--cwd", "out"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let line = BufReader::new(child.stdout.take().unwrap())
            .lines()
            .next()
            .unwrap()
            .unwrap();
        let r: Value = serde_json::from_str(&line).unwrap();
        b.id = r["id"].as_str().unwrap().into();
        b.start(split());
        b.commit("out.pi", "base", "save");
        fs::write(b.path("out.pi/draft"), "keep").unwrap();
        match reason {
            "lost" => {
                child.kill().unwrap();
                child.wait().unwrap();
                b.until(|r| r["postman"] == "lost");
                b.run("", &["stop"], "", 0);
            }
            "timeout" => {
                let dir = b.path(".ranch/swarm").join(&b.id);
                let lock = fs::File::open(dir.join("write.lock")).unwrap();
                lock.lock().unwrap();
                let path = dir.join("build2.json");
                let mut state: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
                state["started_tick"] = json!(state["started_tick"].as_f64().unwrap() - 3601.);
                let tmp = tempfile::NamedTempFile::new_in(dir).unwrap();
                serde_json::to_writer(tmp.as_file(), &state).unwrap();
                tmp.persist(path).unwrap();
            }
            _ => {
                b.run("", &["stop"], "", 0);
            }
        }
        let s = b.until(|r| r["phase"] == "ended");
        assert_eq!(
            s["end_reason"],
            if reason == "lost" { "stopped" } else { reason }
        );
        let closed = b.close();
        child.wait().unwrap();
        let s = b.run("", &["show", &b.id], "", 0);
        assert_eq!(s["parts"][0]["runs"][0]["result"], "stopped");
        assert_eq!(closed["kept"]["worktrees"][0]["member"], "pi");
        assert_eq!(closed["kept"]["branches"][0]["name"], "result.1");
        assert_eq!(b.git("repo", &["show", "result.1:base"]), "save");
        assert_eq!(fs::read_to_string(b.path("out.pi/draft")).unwrap(), "keep");
        assert_eq!(b.git("out.pi", &["branch", "--show-current"]), "result.1\n");
    }
}
