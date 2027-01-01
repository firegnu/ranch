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

    fn run(&self, actor: &str, args: &[&str], input: &str, code: i32) -> Value {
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
        let out = p.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn open(&mut self, parts: Value, code: i32) -> Value {
        let r = self.run(
            "",
            &["build", "-", "--task-file", "task.md", "--cwd", "out"],
            &json!({"parts":parts}).to_string(),
            code,
        );
        if code == 0 {
            self.id = r["id"].as_str().unwrap().into();
        }
        r
    }
}

#[test]
fn invalid_split_never_starts_agents_or_creates_worktrees() {
    let mut b = Build::new();
    let before = b.git("repo", &["worktree", "list", "--porcelain"]);
    let mut parts = json!([
        {"title":"甲","kind":"pi","files":["same"]},
        {"title":"乙","kind":"codex","files":["same"]}
    ]);
    let clash = b.open(parts.clone(), 2);
    assert_eq!(clash["clash"], json!({"parts":[1,2],"files":["same"]}));
    parts[0]["after"] = json!([2]);
    parts[1]["after"] = json!([1]);
    let cycle = b.open(parts, 2);
    assert!(cycle["message"].as_str().unwrap().contains('环'));
    assert_eq!(before, b.git("repo", &["worktree", "list", "--porcelain"]));
    for name in ["leader", "pi", "codex"] {
        assert!(!b.path(&format!("{name}.start")).exists());
    }
}

const REPORT: &str = "做了本份，相关检查通过，没有遗漏";
const CONCLUSION: &str =
    "## 做成了什么\n收齐\n## 怎么验证的\n查文件\n## 没做的和拿主意的\n无\n## 各份\n见说明";

fn split() -> Value {
    json!([
        {"title":"甲","kind":"pi","files":["base"]},
        {"title":"乙","kind":"codex","files":["b"],"after":[1]},
        {"title":"丙","kind":"codex","files":["c"],"after":[1]}
    ])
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

    fn ready(&self) {
        self.lead(&["ready"]);
        self.until(|r| r["parts"][0]["state"] == "working");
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
        let r = b.run(
            "main",
            &["build", "-", "--task-file", "task.md", "--cwd", "out"],
            &json!({"parts":split()}).to_string(),
            0,
        );
        b.id = r["id"].as_str().unwrap().into();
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
        let path = dir.join("build.json");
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
        tmp.persist(path).unwrap();
        drop(lock);
        self.until(|r| r["elapsed"].as_u64().unwrap() >= elapsed);
    }

    fn leader_idle_minute(&self) {
        fs::write(self.path("leader.state"), "idle").unwrap();
        self.until(|r| r["members"][3]["state"] == "waiting");
        self.advance(61);
    }
}

#[test]
fn leader_retries_the_current_job_and_alerts_the_opener_once_per_stall() {
    let b = Build::with_opener("working");
    for n in 1..=2 {
        b.leader_idle_minute();
        b.until(|r| r["members"][3]["state"] == "thinking");
        assert_eq!(b.sent("leader").matches("ranch swarm ready").count(), n);
    }
    b.leader_idle_minute();
    b.until(|r| r["members"][3]["state"] == "stuck" && b.sent("main").contains("组长"));
    fs::write(b.path("main.state"), "idle").unwrap();
    b.advance(61);
    assert_eq!(b.sent("main").lines().count(), 1);
    assert_eq!(b.sent("leader").lines().count(), 2);
    b.lead(&["say", "继续核对"]);
    b.leader_idle_minute();
    b.until(|_| b.sent("leader").matches("ranch swarm ready").count() == 3);
    b.lead(&["consult", "要改范围吗？"]);
    b.leader_idle_minute();
    b.until(|_| b.sent("main").contains("要改范围吗"));
    assert_eq!(b.sent("leader").lines().count(), 3);
    b.run("", &["answer", "1", "不用"], "", 0);
    b.until(|_| b.sent("leader").contains("不用"));
    b.ready();
    b.commit("out.1", "base", "first");
    b.run("pi", &["done", "-"], REPORT, 0);
    fs::write(b.path("leader.state"), "idle").unwrap();
    b.until(|r| r["members"][3]["state"] == "thinking" && b.sent("leader").contains("take 1"));
    b.lead(&["say", "@pi 跑了哪些测试？"]);
    b.leader_idle_minute();
    b.advance(30);
    assert_eq!(b.sent("leader").matches("take 1").count(), 1);
    b.run("pi", &["say", "@组长 跑过单测"], "", 0);
    b.until(|r| r["members"][3]["state"] == "thinking" && b.sent("leader").contains("跑过单测"));
    fs::write(b.path("leader.state"), "idle").unwrap();
    b.until(|r| r["members"][3]["state"] == "waiting");
    b.advance(30);
    assert_eq!(b.sent("leader").matches("take 1").count(), 1);
    b.advance(31);
    b.until(|r| {
        r["members"][3]["state"] == "thinking" && b.sent("leader").matches("take 1").count() == 2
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
        b.run("", &["stop", &format!("{}/{n}", b.id)], "", 0);
    }
    fs::write(b.path("leader.state"), "idle").unwrap();
    b.until(|r| r["members"][3]["state"] == "thinking" && b.sent("leader").contains("conclude"));
    b.leader_idle_minute();
    b.until(|_| b.sent("leader").matches("conclude").count() == 2);
    fs::write(b.path("main.state"), "idle").unwrap();
    fs::write(b.path("leader.failure"), r#"{"message":"额度用完"}"#).unwrap();
    b.until(|r| r["members"][3]["state"] == "stuck" && b.sent("main").contains("额度用完"));
    fs::write(b.path("main.state"), "idle").unwrap();
    b.advance(61);
    assert_eq!(b.sent("main").matches("额度用完").count(), 1);
    fs::remove_file(b.path("leader.failure")).unwrap();
    b.until(|r| {
        r["phase"] == "finishing"
            && r["members"][3]["state"] == "thinking"
            && r["members"][3]["problem"].is_null()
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
    assert_eq!(s["members"][3]["state"], "needs_you");
    assert_eq!(s["members"][3]["problem"], problem);
    b.until(|_| b.sent("main").contains("组长"));
    fs::write(b.path("main.state"), "idle").unwrap();
    b.advance(31);
    fs::write(b.path("leader.state"), "working").unwrap();
    fs::write(b.path("pi.state"), "starting").unwrap();
    b.ready();
    b.advance(2);
    let s = b.run("", &["show"], "", 0);
    assert_eq!(s["members"][3]["state"], "thinking");
    assert!(s["members"][3]["problem"].is_null());
    assert_eq!(s["members"][0]["state"], "thinking");
    assert_eq!(b.sent("main").lines().count(), 1);
    b.advance(30);
    let s = b.until(|r| r["members"][0]["state"] == "needs_you" && b.sent("main").contains("pi"));
    assert_eq!(s["members"][0]["problem"], problem);
    fs::write(b.path("main.state"), "idle").unwrap();
    b.advance(31);
    fs::write(b.path("pi.state"), "working").unwrap();
    b.until(|r| r["members"][0]["state"] == "thinking" && r["members"][0]["problem"].is_null());
    assert_eq!(b.sent("main").matches(problem).count(), 2);
    b.run("", &["stop"], "", 0);
    b.close();
}

#[test]
fn files_can_reuse_settled_scopes_but_still_rejects_active_overlap() {
    let mut b = Build::new();
    let parts = json!([
        {"title":"甲","kind":"pi","files":["base"]},
        {"title":"乙","kind":"codex","files":["b"]},
        {"title":"丙","kind":"agy","files":["c/"]},
        {"title":"丁","kind":"omp","files":["d"]},
        {"title":"戊","kind":"claude","files":["e"],"after":[1]}
    ]);
    b.open(parts, 0);
    b.ready();
    b.commit("out.1", "base", "first");
    b.run("pi", &["done", "-"], REPORT, 0);
    b.lead(&["take", "1"]);
    b.run("", &["stop", &format!("{}/3", b.id)], "", 0);
    fs::remove_file(b.path("omp.instance")).unwrap();
    b.until(|r| r["parts"][3]["state"] == "failed" && r["parts"][4]["state"] == "working");
    b.lead(&["files", "2", "b", "base", "c/file", "d"]);
    let clash = b.run("leader", &["files", "2", "b", "e"], "", 2);
    assert_eq!(clash["clash"], json!({"parts":[2,5],"files":["e"]}));
    let s = b.run("", &["show"], "", 0);
    assert_eq!(s["parts"][1]["files"], json!(["b", "base", "c/file", "d"]));
    b.run("", &["stop"], "", 0);
    b.close();
}

#[test]
fn collected_parts_can_reopen_together_unless_dependent_or_overlapping() {
    let mut b = Build::new();
    b.open(
        json!([
            {"title":"甲","kind":"pi","files":["base"]},
            {"title":"乙","kind":"codex","files":["base"],"after":[1]},
            {"title":"丙","kind":"agy","files":["c"],"after":[2]},
            {"title":"丁","kind":"omp","files":["d"]},
            {"title":"戊","kind":"claude","files":["e"]}
        ]),
        0,
    );
    b.ready();
    for (i, (actor, path)) in [
        ("pi", "base"),
        ("codex", "base"),
        ("agy", "c"),
        ("omp", "d"),
        ("claude", "e"),
    ]
    .into_iter()
    .enumerate()
    {
        let n = (i + 1).to_string();
        b.until(|r| r["parts"][i]["state"] == "working");
        if actor == "claude" {
            b.lead(&["files", "5", "e", "d"]);
        }
        b.commit(&format!("out.{n}"), path, actor);
        b.run(actor, &["done", "-"], REPORT, 0);
        b.lead(&["take", &n]);
    }
    b.lead(&["back", "3", "改丙"]);
    b.lead(&["back", "4", "改丁"]);
    for n in ["1", "2"] {
        let denied = b.run("leader", &["back", n, "还有下游"], "", 4);
        assert!(denied["message"].as_str().unwrap().contains("第 3 份"));
    }
    let clash = b.run("leader", &["back", "5", "改戊"], "", 2);
    assert_eq!(clash["clash"], json!({"parts":[4,5],"files":["d"]}));
    let r = b.run("", &["show"], "", 0);
    assert_eq!(r["parts"][2]["state"], "working");
    assert_eq!(r["parts"][3]["state"], "working");
    assert_eq!(r["parts"][4]["returns"], 0);
    b.run("", &["stop", &format!("{}/3", b.id)], "", 0);
    b.lead(&["back", "1", "改甲"]);
    let clash = b.run("leader", &["back", "2", "改乙"], "", 2);
    assert_eq!(clash["clash"], json!({"parts":[1,2],"files":["base"]}));
    assert!(clash["message"].as_str().unwrap().contains("等第 1 份结束"));
    let r = b.run("", &["show"], "", 0);
    assert_eq!(r["parts"][1]["state"], "collected");
    assert_eq!(r["parts"][1]["returns"], 0);
    b.run("", &["stop", &format!("{}/1", b.id)], "", 0);
    b.lead(&["back", "2", "改乙"]);
    b.run("", &["stop"], "", 0);
    b.close();
}

#[test]
fn unfinished_revision_keeps_prior_merge_distinct_from_missing_parts() {
    let b = Build::with_opener("working");
    b.ready();
    for n in [2, 3] {
        b.run("", &["stop", &format!("{}/{n}", b.id)], "", 0);
    }
    b.commit("out.1", "base", "first");
    b.run("pi", &["done", "-"], REPORT, 0);
    b.lead(&["take", "1"]);
    b.lead(&["back", "1", "还要改"]);
    b.run("", &["stop", &format!("{}/1", b.id)], "", 0);
    b.lead(&["conclude"]);
    let s = b.until(|r| r["postman"] == "exited");
    let warning = "第 1 份没改好，结果分支里是退回前的那版";
    let first = s["conclusion"].as_str().unwrap().lines().next().unwrap();
    assert!(first.contains(warning), "{first}");
    assert!(first.contains("未收进来的份：2、3"));
    assert!(s["parts"][0]["problem"].as_str().unwrap().contains(warning));
    assert!(b.sent("main").contains(warning));
    assert!(b.sent("main").contains("没成的份：2、3"));
    assert_eq!(b.run("", &["ls"], "", 0)["swarms"][0]["collected"], 0);
    assert_eq!(b.git("out", &["show", "HEAD:base"]), "first");
    b.close();
}

#[test]
fn dependents_start_together_from_collected_result() {
    let mut b = Build::new();
    let main = b.git("repo", &["rev-parse", "HEAD"]);
    let initial = b.open(split(), 0);
    assert_eq!(initial["phase"], "checking");
    assert_eq!(initial["parts"][1]["waiting_for"], json!(["pi"]));
    assert!(!b.path("pi.start").exists());
    b.ready();
    b.commit("out.1", "base", "first");
    b.run("pi", &["done", "-"], REPORT, 0);
    fs::remove_file(b.path("pi.instance")).unwrap();
    let s = b.until(|s| s["members"][0]["state"] == "gone");
    assert_eq!(s["parts"][0]["state"], "submitted");
    for name in ["codex.start", "codex-2.start", "out.2", "out.3"] {
        assert!(!b.path(name).exists());
    }
    b.lead(&["take", "1"]);
    let s = b.until(|s| s["parts"][1]["state"] == "working" && s["parts"][2]["state"] == "working");
    assert_eq!(s["parts"][0]["state"], "collected");
    let first = b.git("out", &["rev-parse", "HEAD"]);
    for (dir, name, actor) in [("out.2", "b", "codex"), ("out.3", "c", "codex-2")] {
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
    for n in 1..=3 {
        assert!(!b.path(&format!("out.{n}")).exists());
    }
}

#[test]
fn reject_dirty_and_outside_changes_and_report_extra_repo_paths() {
    let mut b = Build::new();
    fs::write(b.path("repo/old"), "old").unwrap();
    b.open(split(), 0);
    b.ready();
    fs::write(b.path("repo/new"), "new").unwrap();
    b.commit("out.1", "base", "first");
    fs::write(b.path("out.1/dirty"), "draft").unwrap();
    let dirty = b.run("pi", &["done", "-"], REPORT, 4);
    assert!(dirty["message"].as_str().unwrap().contains("dirty"));
    fs::remove_file(b.path("out.1/dirty")).unwrap();
    b.commit("out.1", "outside", "x");
    let outside = b.run("pi", &["done", "-"], REPORT, 4);
    assert!(outside["message"].as_str().unwrap().contains("outside"));
    b.git("out.1", &["revert", "--no-edit", "HEAD"]);
    b.run("pi", &["done", "-"], REPORT, 0);
    b.commit("out.1", "late", "x");
    let late = b.run("leader", &["take", "1"], "", 4);
    assert!(late["message"].as_str().unwrap().contains("late"));
    fs::remove_file(b.path("pi.instance")).unwrap();
    b.until(|r| r["members"][0]["state"] == "gone");
    b.lead(&["back", "1", "交活后又改了范围外的文件"]);
    let failed = b.run("", &["show"], "", 0);
    assert_eq!(failed["parts"][0]["state"], "failed");
    assert!(
        failed["parts"][0]["problem"]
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
fn merge_conflicts_return_twice_then_block_only_dependents() {
    let mut b = Build::new();
    let mut parts = split();
    parts[2]["after"] = json!([]);
    b.open(parts, 0);
    b.ready();
    b.until(|s| s["parts"][2]["state"] == "working");
    b.commit("out.1", "base", "first");
    b.commit("out", "base", "conflict");
    let baseline = b.git("out", &["rev-parse", "HEAD"]);
    for attempt in 1..=3 {
        b.run("pi", &["done", "-"], REPORT, 0);
        b.lead(&["take", "1"]);
        let r = b.run("", &["show"], "", 0);
        assert_eq!(r["parts"][0]["returns"], attempt.min(2));
        assert_eq!(
            r["parts"][0]["state"],
            if attempt < 3 { "working" } else { "failed" }
        );
        assert_eq!(b.git("out", &["rev-parse", "HEAD"]), baseline);
        assert_eq!(b.git("out", &["status", "--porcelain"]), "");
    }
    b.commit("out.3", "c", "third");
    b.run("codex-2", &["done", "-"], REPORT, 0);
    b.lead(&["take", "3"]);
    b.lead(&["conclude"]);
    let r = b.until(|r| r["phase"] == "ended");
    assert_eq!(r["parts"][1]["state"], "stopped");
    assert!(
        r["conclusion"]
            .as_str()
            .unwrap()
            .starts_with("未收进来的份：1、2\n")
    );
    assert!(!b.path("codex.start").exists());
    assert!(!b.path("out.2").exists());
    b.close();
    assert_eq!(b.git("repo", &["show", "result:c"]), "third");
    assert!(b.path("out.1").exists());
}

#[test]
fn timeout_stop_and_lost_postman_preserve_uncollected_work() {
    use std::io::{BufRead, BufReader};
    for reason in ["timeout", "stopped", "lost"] {
        let mut b = Build::new();
        // Keep the postman as our own child so the lost case can kill exactly that process.
        fs::write(b.path("plan.json"), json!({"parts":split()}).to_string()).unwrap();
        let exe = std::env::current_exe().unwrap();
        let mut child = b
            .command(&exe.parent().unwrap().parent().unwrap().join("ranch"))
            .args([
                "swarm",
                "__build",
                "plan.json",
                "--task-file",
                "task.md",
                "--cwd",
                "out",
            ])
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
        b.ready();
        b.commit("out.1", "base", "save");
        fs::write(b.path("out.1/draft"), "keep").unwrap();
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
                let path = dir.join("build.json");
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
        assert_eq!(closed["kept"][0]["branch"], "result.1");
        assert_eq!(b.git("repo", &["show", "result.1:base"]), "save");
        assert_eq!(fs::read_to_string(b.path("out.1/draft")).unwrap(), "keep");
        assert_eq!(b.git("out.1", &["branch", "--show-current"]), "result.1\n");
    }
}
