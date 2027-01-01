use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::OnceLock,
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

struct Swarm {
    home: TempDir,
    id: String,
    chief: String,
}

fn report(answer: &str) -> String {
    format!("## 答案\n{answer}\n## 怎么验证的\n查材料\n## 没谈拢的\n无\n## 关键留言\ng1 #1")
}

impl Swarm {
    fn new(names: &str, advisor: bool) -> Self {
        static BIN: OnceLock<TempDir> = OnceLock::new();
        let bin = BIN.get_or_init(|| {
            let dir = tempfile::tempdir().unwrap();
            assert!(
                Command::new("rustc")
                    .arg("--edition=2024")
                    .arg(
                        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/group_corral.rs")
                    )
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
        let mut h = Self {
            home,
            id: String::new(),
            chief: String::new(),
        };
        let mut args = vec!["start", "题目", "--with", names, "--turns", "1"];
        if advisor {
            fs::write(h.file("ranch/main", "instance"), "original").unwrap();
            args.extend(["--advisor", "ranch/main"]);
        }
        let s = h.run("", &args, 0);
        h.id = s["id"].as_str().unwrap().into();
        h.chief = s["head"]["agent"].as_str().unwrap().into();
        h.until(|s| {
            s["groups"].as_array().unwrap().iter().all(|g| {
                g["members"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|m| m["state"] != "starting")
            })
        });
        h
    }

    fn file(&self, agent: &str, suffix: &str) -> PathBuf {
        self.home
            .path()
            .join(format!("{}.{suffix}", agent.replace('/', "_")))
    }

    fn dir(&self) -> PathBuf {
        self.home.path().join(".ranch/swarm").join(&self.id)
    }

    fn run(&self, agent: &str, args: &[&str], code: i32) -> Value {
        let exe = std::env::current_exe().unwrap();
        let dir = self.home.path();
        let mut cmd = Command::new(exe.parent().unwrap().parent().unwrap().join("ranch"));
        cmd.arg("swarm")
            .env_clear()
            .current_dir(dir)
            .env("HOME", dir)
            .env("CORRAL_HOME", dir)
            .env("PATH", dir);
        if !agent.is_empty() {
            cmd.env("CORRAL_NAME", agent).env(
                "CORRAL_INSTANCE",
                fs::read_to_string(self.file(agent, "instance")).unwrap(),
            );
        }
        let out = if let ["conclude", answer] = args {
            let mut p = cmd
                .arg("conclude")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            p.stdin
                .take()
                .unwrap()
                .write_all(report(answer).as_bytes())
                .unwrap();
            p.wait_with_output().unwrap()
        } else {
            cmd.args(args).output().unwrap()
        };
        assert_eq!(out.status.code(), Some(code), "{agent} {args:?} {out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn until(&self, done: impl Fn(&Value) -> bool) -> Value {
        let start = Instant::now();
        loop {
            let s = self.run("", &["show", &self.id], 0);
            if done(&s) {
                return s;
            }
            assert!(start.elapsed() < Duration::from_secs(40), "{s}");
            thread::sleep(Duration::from_millis(80));
        }
    }

    fn called(&self, agent: &str) -> bool {
        fs::remove_file(self.file(agent, "call")).is_ok()
    }

    fn chief_turn(&self) -> Value {
        self.until(|s| s["phase"] == "meeting" && self.called(&self.chief))
    }

    fn respond(&self, board: &Value, answer: &str) {
        let id = board["id"].as_str().unwrap();
        for m in board["members"].as_array().unwrap() {
            let agent = m["agent"].as_str().unwrap();
            if self.called(agent) {
                let actual = self.run("", &["show", id], 0);
                let args: &[_] = match actual["phase"].as_str().unwrap() {
                    "concluding" | "revising" => &["conclude", answer],
                    "reviewing" => &["say", "同意"],
                    "discussing" => &["say", "核过了"],
                    other => panic!("{other}"),
                };
                assert_eq!(self.run(agent, args, 0)["id"], id);
            }
        }
    }

    fn groups(&self) -> Value {
        let s = self.run("", &["show"], 0);
        for g in s["groups"].as_array().unwrap() {
            if g["phase"] == "first_round" {
                for m in g["members"].as_array().unwrap() {
                    if m["role"] == "member" {
                        self.run(m["agent"].as_str().unwrap(), &["say", "证据"], 0);
                    }
                }
            }
        }
        self.until(|s| {
            if s["phase"] == "meeting" {
                return self.called(&self.chief);
            }
            for g in s["groups"].as_array().unwrap() {
                self.respond(g, "本组结论");
            }
            s["postman"] == "exited"
        })
    }

    fn finish(&self, answer: &str) -> Value {
        self.run(&self.chief, &["say", "【收场】"], 0);
        self.until(|s| {
            self.respond(&s["meeting"], answer);
            s["postman"] == "exited"
        })
    }

    // As in the single-board tests, advance just this fixture's awake clock.
    fn expire(&self) {
        let dir = self.dir();
        let lock = fs::File::open(dir.join("write.lock")).unwrap();
        lock.lock().unwrap();
        let path = dir.join("top/state.json");
        let mut r: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let t = r["waiting"]["started_tick"].as_f64().unwrap();
        r["waiting"]["started_tick"] = json!(t - 301.);
        r["started_tick"] = json!(r["started_tick"].as_f64().unwrap() - 301.);
        let tmp = tempfile::NamedTempFile::new_in(dir).unwrap();
        serde_json::to_writer(tmp.as_file(), &r).unwrap();
        tmp.persist(path).unwrap();
    }
}

#[test]
fn consult_advisor_user_and_timeout() {
    let h = Swarm::new("codex:11", true);
    h.groups();
    h.run(&h.chief, &["consult", "材料在哪？"], 0);
    let s = h.until(|_| h.called("ranch/main"));
    assert_eq!(s["waiting_for"], "question");
    assert_eq!(s["questions"][0]["to"], "ranch/main");
    assert_eq!(h.run("", &["ls"], 0)["swarms"][0]["open_questions"], 1);
    let sent = fs::read_to_string(h.file("ranch/main", "sent")).unwrap();
    assert!(sent.contains(&format!("ranch swarm answer {} 1", h.id)));
    fs::write(h.file("other", "instance"), "other").unwrap();
    h.run("other", &["answer", "1", "冒答"], 4);
    h.run("ranch/main", &["answer", &h.id, "1", "在文档里"], 0);
    h.run("", &["answer", "1", "重复"], 4);
    let s = h.chief_turn();
    assert_eq!(s["questions"][0]["answered_by"], "ranch/main");
    assert!(s["waiting_for"].is_null());
    let top = h.run("", &["show", &format!("{}/top", h.id)], 0);
    assert_eq!(top["messages"][3]["role"], "advisor");
    h.finish("已核对");

    let h = Swarm::new("codex:11", false);
    h.groups();
    h.run(&h.chief, &["consult", "哪一份？"], 0);
    let s = h.run("", &["show"], 0);
    assert!(s["questions"][0]["to"].is_null());
    h.run("", &["answer", "1", "第二份"], 0);
    assert_eq!(h.chief_turn()["questions"][0]["answered_by"], "用户");
    h.run(&h.chief, &["consult", "缺哪一页？"], 0);
    h.expire();
    assert_eq!(h.chief_turn()["questions"][1]["state"], "expired");
    let end = h.finish("还缺材料");
    let text = end["conclusion"].as_str().unwrap();
    assert!(text.lines().next().unwrap().contains("缺哪一页？"));
    assert!(text.ends_with(&report("还缺材料")));

    h.run("", &["ask", &h.id, "再核对材料"], 0);
    h.run("", &["answer", "2", "缺第三页"], 0);
    assert_eq!(h.chief_turn()["questions"][1]["state"], "answered");
    let end = h.finish("已补齐材料");
    assert_eq!(end["conclusion"], report("已补齐材料"));
}

#[test]
fn ask_group_once_and_report_success_or_failure() {
    for success in [true, false] {
        let h = Swarm::new("codex:11", false);
        h.groups();
        let g = format!("{}/g2", h.id);
        h.run(&h.chief, &["ask", &g, "再查一次"], 0);
        let s = h.run("", &["show"], 0);
        assert_eq!(s["waiting_for"], "g2");
        assert_eq!(s["groups"][1]["postman"], "running");
        assert_eq!(s["groups"][1]["has_conclusion"], true);
        let board = h.run("", &["show", &g], 0);
        let q = board["messages"].as_array().unwrap().last().unwrap();
        assert_eq!(q["from"], "总组长");
        assert_eq!(q["role"], "leader");
        assert_eq!(q["text"], "再查一次");
        if success {
            h.run("", &["tell", &g, "@组长 收场吧"], 0);
        } else {
            h.run("", &["stop", &g], 0);
        }
        h.until(|s| {
            if s["waiting_for"].is_null() {
                return h.called(&h.chief);
            }
            if success {
                h.respond(&s["groups"][1], "补查结果");
            }
            false
        });
        let board = h.run("", &["show", &g], 0);
        assert_eq!(board["round"], 2);
        assert_eq!(
            board["conclusion"],
            report(if success {
                "补查结果"
            } else {
                "本组结论"
            })
        );
        let top = h.run("", &["show", &format!("{}/top", h.id)], 0);
        let msg = top["messages"].as_array().unwrap().last().unwrap();
        assert_eq!(msg["role"], "conclusion");
        assert_eq!(msg["from"], "g2");
        assert_eq!(
            msg["text"],
            if success {
                report("补查结果")
            } else {
                "g2 没谈成，结论仍是上一份".into()
            }
        );
        h.run(&h.chief, &["ask", &g, "再问"], 4);
        h.finish("总结");
    }
}

#[test]
fn whole_follow_up_replaces_only_on_success() {
    let h = Swarm::new("codex:11", false);
    h.groups();
    h.finish("第一份");
    let s = h.run("", &["ask", &h.id, "再核对"], 0);
    assert_eq!(s["phase"], "meeting");
    assert_eq!(s["round"], 2);
    assert_eq!(s["conclusion"], report("第一份"));
    assert_eq!(s["groups"][0]["postman"], "exited");
    h.chief_turn();
    let end = h.finish("第二份");
    assert_eq!(end["rounds"][0]["conclusion"], report("第一份"));
    assert_eq!(end["conclusion"], report("第二份"));
    h.run("", &["ask", "还有吗"], 0);
    h.run("", &["stop"], 0);
    let end = h.until(|s| s["postman"] == "exited");
    assert_eq!(end["conclusion"], report("第二份"));
    assert_eq!(end["rounds"][2]["end_reason"], "stopped");
    assert!(end["rounds"][2]["conclusion"].is_null());
}

#[test]
fn stop_and_close_during_group_follow_up() {
    let h = Swarm::new("codex:11", false);
    h.groups();
    h.run(&h.chief, &["ask", &format!("{}/g2", h.id), "查证"], 0);
    h.run("", &["stop"], 0);
    h.run("", &["close"], 0);
    let s = h.until(|s| s["postman"] == "exited");
    assert_eq!(s["groups"][1]["phase"], "closed");
    assert_eq!(s["meeting"]["phase"], "closed");
    assert!(s["waiting_for"].is_null());
    assert!(!fs::read_dir(h.home.path()).unwrap().any(|entry| {
        entry
            .unwrap()
            .path()
            .extension()
            .is_some_and(|ext| ext == "instance")
    }));
}

#[test]
fn failed_worker_does_not_block_other_groups_or_the_single_result() {
    for meeting in [true, false] {
        let h = Swarm::new(if meeting { "codex:15" } else { "codex:11" }, false);
        if !meeting {
            fs::remove_file(h.file(&h.chief, "instance")).unwrap();
        }
        let group = h.dir().join("g1");
        fs::set_permissions(&group, fs::Permissions::from_mode(0o500)).unwrap();
        let s = h.until(|s| {
            s["groups"][0]["end_reason"] == "failed" && (meeting || s["head"]["state"] == "gone")
        });
        fs::set_permissions(&group, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(s["phase"], "groups");
        let s = h.groups();
        let end = if meeting {
            assert_eq!(s["phase"], "meeting");
            h.finish("总结")
        } else {
            assert!(s["head"]["problem"].is_string());
            assert!(s["meeting"].is_null());
            s
        };
        assert_eq!(end["end_reason"], "done");
        let answer = if meeting { "总结" } else { "本组结论" };
        assert_eq!(
            end["conclusion"],
            format!("未谈成的组：g1\n{}", report(answer))
        );
    }
}
