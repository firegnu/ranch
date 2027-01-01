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

const NAMES: &str = "claude:3,codex:3,agy:2,pi:2,omp";
const REPORT: &str = "## 答案\n结论\n## 怎么验证的\n查材料\n## 没谈拢的\n无\n## 关键留言\ng1 #1\n";

fn key(agent: &str, suffix: &str) -> String {
    format!("{}.{suffix}", agent.replace('/', "_"))
}

impl Home {
    fn new() -> Self {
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
        let dir = tempfile::tempdir().unwrap();
        symlink(bin.path().join("corral"), dir.path().join("corral")).unwrap();
        Self(dir)
    }

    fn run(&self, agent: &str, args: &[&str], code: i32) -> Value {
        let exe = std::env::current_exe().unwrap();
        let dir = self.0.path();
        let mut cmd = Command::new(exe.parent().unwrap().parent().unwrap().join("ranch"));
        cmd.arg("swarm")
            .args(args)
            .env_clear()
            .current_dir(dir)
            .env("HOME", dir)
            .env("CORRAL_HOME", dir)
            .env("PATH", dir);
        if !agent.is_empty() {
            cmd.env("CORRAL_NAME", agent).env(
                "CORRAL_INSTANCE",
                fs::read_to_string(dir.join(key(agent, "instance"))).unwrap(),
            );
        }
        let mut p = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        if args == ["conclude"] {
            p.stdin
                .take()
                .unwrap()
                .write_all(REPORT.as_bytes())
                .unwrap();
        }
        let out = p.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(code), "{agent} {args:?} {out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn until(&self, condition: impl Fn(&Value) -> bool) -> Value {
        let start = Instant::now();
        loop {
            let s = self.run("", &["show"], 0);
            if condition(&s) {
                return s;
            }
            assert!(start.elapsed() < Duration::from_secs(40), "{s}");
            thread::sleep(Duration::from_millis(60));
        }
    }

    fn ready(&self) -> Value {
        self.until(|s| {
            s["groups"].as_array().unwrap().iter().all(|g| {
                g["members"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|m| m["state"] != "starting")
            })
        })
    }

    // Respond to actual calls. Verify each agent's implicit destination, including
    // the same leader speaking first in a group and later as its representative.
    fn discuss(&self, s: &Value, stop_at_meeting: bool) -> Value {
        for g in s["groups"].as_array().unwrap() {
            if g["phase"] == "ended" {
                continue;
            }
            for m in g["members"].as_array().unwrap() {
                if m["role"] == "member" && m["state"] != "failed" {
                    let reply = self.run(m["agent"].as_str().unwrap(), &["say", "各自的证据"], 0);
                    assert_eq!(reply["id"], g["id"]);
                }
            }
        }
        self.until(|s| {
            if stop_at_meeting && s["phase"] == "meeting" {
                return true;
            }
            for board in s["groups"]
                .as_array()
                .unwrap()
                .iter()
                .chain([&s["meeting"]])
            {
                if board.is_null() || board["phase"] == "ended" {
                    continue;
                }
                for m in board["members"].as_array().unwrap() {
                    let agent = m["agent"].as_str().unwrap();
                    let call = self.0.path().join(key(agent, "call"));
                    if !call.exists() {
                        continue;
                    }
                    fs::remove_file(call).unwrap();
                    let actual = self.run("", &["show", board["id"].as_str().unwrap()], 0);
                    let args: &[_] = match actual["phase"].as_str().unwrap() {
                        "concluding" | "revising" => &["conclude"],
                        "reviewing" => &["say", "同意"],
                        "discussing" if m["role"] == "leader" => &["say", "【收场】"],
                        phase => panic!("{phase}"),
                    };
                    assert_eq!(self.run(agent, args, 0)["id"], board["id"]);
                }
            }
            s["postman"] == "exited"
        })
    }
}

#[test]
fn eleven_members_one_meeting_one_notification() {
    let h = Home::new();
    fs::write(h.0.path().join("ranch_main.instance"), "original").unwrap();
    let s = h.run(
        "ranch/main",
        &["start", "同一题", "--with", NAMES, "--task", "R97"],
        0,
    );
    let id = s["id"].as_str().unwrap();
    assert_eq!(s["phase"], "groups");
    assert!(s["meeting"].is_null());
    for k in ["members", "messages", "last_n", "draft"] {
        assert!(s.get(k).is_none());
    }
    assert_eq!(s["groups"].as_array().unwrap().len(), 2);
    assert_eq!(s["groups"][0]["members"][0]["state"], "starting");
    let ready = h.ready();
    let ls = h.run("", &["ls"], 0);
    assert_eq!(ls["swarms"].as_array().unwrap().len(), 1);
    let row = &ls["swarms"][0];
    assert_eq!(row["groups"], 2);
    assert_eq!(row["task"], "R97");
    assert_eq!(
        row["members"],
        json!([
            "g1/claude",
            "g1/claude-2",
            "g1/codex",
            "g1/agy",
            "g1/pi",
            "g1/omp",
            "g1/组长",
            "g2/claude",
            "g2/codex",
            "g2/codex-2",
            "g2/agy",
            "g2/pi",
            "g2/组长",
            "总组长"
        ])
    );
    for member in row["members"].as_array().unwrap() {
        let suffix = member
            .as_str()
            .unwrap()
            .replace("总组长", "top/leader")
            .replace("组长", "leader");
        let name = format!("swarm/{id}/{suffix}");
        let start: Vec<String> = serde_json::from_str(
            &fs::read_to_string(h.0.path().join(key(&name, "start"))).unwrap(),
        )
        .unwrap();
        assert_eq!(start[1], name);
        for label in [
            format!("swarm={id}"),
            format!("group={}", suffix.split_once('/').unwrap().0),
        ] {
            assert!(start.windows(2).any(|w| w == ["--label", &label]));
        }
    }
    let end = h.discuss(&ready, false);
    assert_eq!(end["end_reason"], "done");
    assert_eq!(end["conclusion"], REPORT);
    assert_eq!(
        end["meeting"]["members"][0]["agent"],
        format!("swarm/{id}/g1/leader")
    );
    let top = h.run("", &["show", &format!("{id}/top")], 0);
    assert_eq!(top["messages"][0]["text"], REPORT);
    assert_eq!(top["messages"][1]["role"], "conclusion");
    assert_eq!(top["messages"][2]["from"], "总组长");
    assert_eq!(
        fs::read_to_string(h.0.path().join("ranch_main.sent"))
            .unwrap()
            .lines()
            .count(),
        1
    );
}

#[test]
fn missing_group_with_two_or_one_remaining() {
    for (names, meeting) in [("codex:15", true), (NAMES, false)] {
        let h = Home::new();
        fs::write(h.0.path().join("reject"), "/g2/leader").unwrap();
        h.run("", &["start", "题目", "--with", names], 0);
        let end = h.discuss(&h.ready(), false);
        assert_eq!(end["groups"][1]["end_reason"], "failed");
        assert_eq!(end["meeting"].is_object(), meeting);
        let result = end["conclusion"].as_str().unwrap();
        let (missing, text) = result.split_once('\n').unwrap();
        assert!(missing.contains("g2"));
        assert_eq!(text, REPORT);
    }
}

#[test]
fn stop_and_close_while_starting() {
    let h = Home::new();
    fs::write(h.0.path().join("slow"), "").unwrap();
    let s = h.run("", &["start", "题目", "--with", NAMES], 0);
    let id = s["id"].as_str().unwrap();
    let name = format!("swarm/{id}/g1/claude");
    h.until(|_| h.0.path().join(key(&name, "start")).exists());
    assert!(!h.0.path().join(key(&name, "instance")).exists());
    h.run("", &["stop"], 0);
    h.run("", &["close"], 0);
    assert!(!fs::read_dir(h.0.path()).unwrap().any(|e| {
        e.unwrap()
            .path()
            .extension()
            .is_some_and(|ext| ext == "instance")
    }));
    assert_eq!(h.run("", &["show", id], 0)["phase"], "closed");
}

#[test]
fn a_leader_uses_both_boards_and_reads_are_scoped() {
    let h = Home::new();
    let s = h.run("", &["start", "题目", "--with", NAMES], 0);
    let id = s["id"].as_str().unwrap();
    let g1 = format!("{id}/g1");
    let g2 = format!("{id}/g2");
    let top = format!("{id}/top");
    let member = format!("swarm/{g1}/claude");
    let leader = format!("swarm/{g1}/leader");
    let chief = format!("swarm/{top}/leader");
    let ready = h.ready();
    h.run(&member, &["show", &g1], 4);
    h.discuss(&ready, true);
    h.run(&member, &["show", &g1], 0);
    h.run(&member, &["show", &g2], 4);
    h.run(&member, &["watch", &top], 4);
    h.run(&chief, &["show", &g1], 4);
    h.run(&chief, &["show", &top], 0);
    h.run(&leader, &["show", &g2], 4);
    let group = h.run(&leader, &["show", &g1], 0);
    assert!(
        group["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["from"] == "组长")
    );
    let called = |name| h.0.path().join(key(name, "call")).exists();
    h.until(|_| called(&chief));
    h.run(&chief, &["say", "@g1 请解释"], 0);
    h.until(|_| called(&leader));
    assert_eq!(h.run(&leader, &["say", "本组的解释"], 0)["id"], top);
    let meeting = h.run(&leader, &["show", &top, "--after", "3"], 0);
    assert_eq!(meeting["messages"][0]["from"], "g1");
    assert_eq!(meeting["messages"][0]["role"], "member");
    assert_eq!(
        h.run(&leader, &["show", &g1], 0)["messages"],
        group["messages"]
    );
    h.run("", &["stop"], 0);
    h.until(|s| s["postman"] == "exited");
}

#[test]
fn plan_matches_start() {
    let h = Home::new();
    let roster = json!({"members":[{"kind":"pi","count":3},{"kind":"codex","count":5},{"kind":"pi","count":5}],
        "leader":{"model":"opus","effort":"high"}});
    fs::write(h.0.path().join("list"), roster.to_string()).unwrap();
    let plan = h.run("", &["plan", "--roster", "list"], 0);
    assert_eq!(plan["members"], 13);
    assert_eq!(plan["agents"], 17);
    assert_eq!(plan["grouped"], true);
    let s = h.run("", &["start", "题目", "--roster", "list"], 0);
    let groups: Vec<_> = s["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            g["members"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|m| m["role"] == "member")
                .map(|m| &m["id"])
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(json!(groups), plan["groups"]);
    h.run("", &["stop"], 0);
    h.run("", &["close"], 0);
}
