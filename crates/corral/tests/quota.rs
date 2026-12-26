//! The public query and the actual status line command, with isolated homes and fake programs.
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

struct Lab(tempfile::TempDir);

impl Lab {
    fn new() -> Self {
        let lab = Self(tempfile::tempdir_in("/tmp").unwrap());
        fs::write(lab.root().join("events"), start_event(1704067200.0)).unwrap();
        lab
    }
    fn root(&self) -> &Path {
        self.0.path()
    }
    fn command(&self, program: &str) -> Command {
        let mut cmd = Command::new(program);
        cmd.env_clear()
            .env("HOME", self.root())
            .env("CORRAL_HOME", self.root().join("pens"))
            .env("CODEX_HOME", self.root().join("custom"))
            .env("SHELL", "/bin/sh")
            .env("PATH", self.root());
        cmd
    }
    fn corral(&self) -> Command {
        self.command(env!("CARGO_BIN_EXE_corral"))
    }
    fn quota(&self) -> Value {
        let out = self.corral().arg("quota").output().unwrap();
        assert!(out.status.success(), "{out:?}");
        assert!(out.stderr.is_empty());
        let result: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(result["ok"], true);
        assert!(result["now"].is_number());
        result
    }
    fn program(&self, name: &str, body: &str) {
        let path = self.root().join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    }
}

#[test]
fn top_level_help_lists_quota() {
    let out = Lab::new().corral().arg("--help").output().unwrap();
    assert!(out.status.success());
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .split(['|', ' ', '\n'])
            .any(|s| s == "quota")
    );
}

#[test]
fn fixed_providers_and_unknown_reasons() {
    let lab = Lab::new();
    lab.program("claude", "exit 1");
    lab.program("codex", "exit 1");
    assert_eq!(
        lab.quota()["providers"],
        json!([
            {"name":"claude","reason":"no_data","windows":[]},
            {"name":"codex","reason":"no_data","windows":[]},
            {"name":"agy","reason":"not_installed","windows":[]}
        ])
    );
    let out = lab.corral().args(["quota", "extra"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["error"],
        "usage"
    );
}

fn count(time: &str, limits: Value) -> String {
    format!(
        "{}\n",
        json!({"timestamp":time,"type":"event_msg",
        "payload":{"type":"token_count","rate_limits":limits,"info":"private"}})
    )
}

#[test]
fn codex_uses_the_latest_sample_across_tails_and_expires_each_window() {
    let lab = Lab::new();
    lab.program("codex", "exit 1");
    let dir = lab.root().join("custom/sessions/2024/01/01");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("rollout-one.jsonl");
    let t = "2024-01-01T00:00:01.250Z";
    fs::write(&file, "broken\n").unwrap();
    assert_eq!(lab.quota()["providers"][1]["reason"], "failed");
    fs::write(&file, count(t, Value::Null)).unwrap();
    assert_eq!(lab.quota()["providers"][1]["reason"], "no_data");
    let old = count(
        "2024-01-01T00:00:00.000Z",
        json!({"primary":{"used_percent":2,"window_minutes":60}}),
    );
    let latest = count(
        t,
        json!({"primary":{"used_percent":24.5,"window_minutes":10080,"resets_at":4102444800_i64},"secondary":null}),
    );
    fs::write(
        &file,
        format!("{old}{latest}{}{{\"type\":", count(t, Value::Null)),
    )
    .unwrap();
    fs::write(dir.join("rollout-other.jsonl"), &old).unwrap();
    fs::write(dir.join("rollout-bad.jsonl"), "broken\n").unwrap();
    assert_eq!(
        lab.quota()["providers"][1],
        json!({"name":"codex","reason":null,"windows":[
            {"id":"primary","group":null,"minutes":10080,"used_percent":24.5,"resets_at":4102444800_i64,"at":1704067201.25}
        ]})
    );
    fs::write(
        &file,
        count(
            t,
            json!({
                "primary":{"used_percent":11,"window_minutes":25,"resets_at":1704067202},
                "secondary":{"used_percent":55,"window_minutes":360,"resets_at":null}
            }),
        ),
    )
    .unwrap();
    assert_eq!(
        lab.quota()["providers"][1]["windows"],
        json!([
            {"id":"primary","group":null,"minutes":25,"used_percent":null,"resets_at":null,"at":1704067201.25},
            {"id":"secondary","group":null,"minutes":360,"used_percent":null,"resets_at":null,"at":1704067201.25}
        ])
    );
    fs::write(&file, count(t,json!({"primary":null,"secondary":{"used_percent":null,"window_minutes":null,"resets_at":4102444800_i64}}))).unwrap();
    assert_eq!(
        lab.quota()["providers"][1]["windows"],
        json!([
            {"id":"secondary","group":null,"minutes":null,"used_percent":null,"resets_at":4102444800_i64,"at":1704067201.25}
        ])
    );
    fs::write(&file, format!("{latest}{}\n", "x".repeat(128 * 1024))).unwrap();
    assert_eq!(
        lab.quota()["providers"][1]["windows"][0]["at"],
        1704067200.0
    );
}

impl Lab {
    fn settings(&self, args: &[&str]) -> Value {
        self.settings_at("project", args)
    }
    fn settings_at(&self, dir: &str, args: &[&str]) -> Value {
        let cwd = self.root().join(dir);
        fs::create_dir_all(&cwd).unwrap();
        self.program(
            "claude",
            r#"printf '%s' "$2" > "$HOME/args"; exec /bin/cat"#,
        );
        let out = self
            .corral()
            .args(["start", "ranch/test-quota", "--label", "role=test", "--cwd"])
            .arg(&cwd)
            .args([
                "--env",
                &format!("CLAUDE_CONFIG_DIR={}", self.root().join("cfg").display()),
                "--",
            ])
            .arg(self.root().join("claude"))
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let end = Instant::now() + Duration::from_secs(4);
        let mut settings = None;
        while Instant::now() < end {
            if let Ok(b) = fs::read(self.root().join("args"))
                && let Ok(s) = serde_json::from_slice(&b)
            {
                settings = Some(s);
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(
            self.corral()
                .args(["stop", "ranch/test-quota"])
                .output()
                .unwrap()
                .status
                .success()
        );
        fs::remove_file(self.root().join("args")).unwrap();
        settings.unwrap()
    }
    fn config(&self, path: &str, command: &str) {
        let path = self.root().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            path,
            json!({"statusLine":{"type":"command","command":command,"padding":4}}).to_string(),
        )
        .unwrap();
    }
}

fn render(lab: &Lab, command: &str, body: &str, code: i32) -> Vec<u8> {
    let mut child = lab
        .command("/bin/sh")
        .env("CORRAL_INSTANCE", "test")
        .env("CORRAL_EVENTS", lab.root().join("events"))
        .args(["-c", command])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(body.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(code), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    out.stdout
}

#[test]
fn claude_wraps_only_an_existing_command_in_settings_order() {
    let lab = Lab::new();
    assert!(lab.settings(&[]).get("statusLine").is_none());
    for (path, label) in [
        ("cfg/settings.json", "user"),
        ("project/.claude/settings.json", "project"),
        ("project/.claude/settings.local.json", "local"),
    ] {
        lab.config(path, &format!("printf '{label}'; /bin/cat"));
        let before = fs::read(lab.root().join(path)).unwrap();
        let settings = lab.settings(&[]);
        assert!(settings["hooks"]["Stop"].is_array());
        assert!(settings["statusLine"].get("padding").is_none());
        let command = settings["statusLine"]["command"].as_str().unwrap();
        assert_eq!(
            render(&lab, command, "{}\n", 0),
            format!("{label}{{}}\n").as_bytes()
        );
        assert_eq!(fs::read(lab.root().join(path)).unwrap(), before);
    }
    for args in [vec!["--settings", "{}"], vec!["--settings=other.json"]] {
        assert!(lab.settings(&args).get("statusLine").is_none());
    }
    // Do not replace a higher-priority command we cannot reliably decode.
    fs::write(lab.root().join("project/.claude/settings.local.json"), "{").unwrap();
    assert!(lab.settings(&[]).get("statusLine").is_none());
}

#[test]
fn claude_prefers_main_repo_local_settings_even_in_linked_worktree_subdirectories() {
    let lab = Lab::new();
    for args in [
        vec!["init", "-q", "main"],
        vec![
            "-C",
            "main",
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "test",
        ],
        vec![
            "-C",
            "main",
            "worktree",
            "add",
            "-q",
            "--detach",
            "../linked",
        ],
    ] {
        let out = Command::new("git")
            .env_clear()
            .env("HOME", lab.root())
            .current_dir(lab.root())
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    }
    lab.config("cfg/settings.json", "echo user");
    lab.config("main/.claude/settings.local.json", "echo main");
    std::os::unix::fs::symlink("main/sub", lab.root().join("link")).unwrap();
    for dir in ["main/sub", "linked", "linked/sub", "link"] {
        lab.config(&format!("{dir}/.claude/settings.local.json"), "echo cwd");
        let settings = lab.settings_at(dir, &[]);
        let command = settings["statusLine"]["command"].as_str().unwrap();
        assert_eq!(render(&lab, command, "{}", 0), b"main\n", "{dir}");
    }
    fs::write(lab.root().join("linked/.git"), "gitdir: missing\n").unwrap();
    assert!(
        lab.settings_at("linked/sub", &[])
            .get("statusLine")
            .is_none()
    );
}

#[test]
fn claude_does_not_inherit_home_repo_local_settings_in_a_subdirectory() {
    let lab = Lab::new();
    assert!(
        Command::new("git")
            .env_clear()
            .env("HOME", lab.root())
            .current_dir(lab.root())
            .args(["init", "-q"])
            .status()
            .unwrap()
            .success()
    );
    lab.config(".claude/settings.local.json", "echo home");
    lab.config("cfg/settings.json", "echo user");
    let settings = lab.settings(&[]);
    let command = settings["statusLine"]["command"].as_str().unwrap();
    assert_eq!(render(&lab, command, "{}", 0), b"user\n");
}

#[test]
fn user_status_line_survives_storage_error_missing_helper_and_old_helper() {
    let lab = Lab::new();
    lab.config(
        "cfg/settings.json",
        r#"/bin/cat; printf '\033[32msecond line\033[0m\n'; exit 7"#,
    );
    let settings = lab.settings(&[]);
    let command = settings["statusLine"]["command"].as_str().unwrap();
    let helper = lab.root().join("pens/.runtime/helper");
    status_input(&lab, 2);
    let input = format!(
        "{}\n\n",
        json!({"transcript_path":lab.root().join("sample-2.jsonl"),"session_id":"private","cwd":"quote ' $x","text":"内容".repeat(16000),"rate_limits":{"five_hour":{"used_percentage":20}}})
    );
    let check = || {
        assert_eq!(
            render(&lab, command, &input, 7),
            format!("{input}\x1b[32msecond line\x1b[0m\n").as_bytes()
        )
    };
    fs::write(lab.root().join("pens/.quota"), "not a directory").unwrap();
    check();
    fs::remove_file(&helper).unwrap();
    check();
    lab.program(
        "pens/.runtime/helper",
        "echo unsupported; echo error >&2; exit 1",
    );
    check();
}

fn status_input(lab: &Lab, second: u8) -> String {
    let path = lab.root().join(format!("sample-{second}.jsonl"));
    let record = json!({"type":"assistant","sessionId":"private","timestamp":format!("2024-01-01T00:00:{second:02}.123Z"),"message":{"content":"private","stop_reason":"end_turn"}});
    let trailing = json!({"type":"attachment","data":"x".repeat(70000)});
    fs::write(&path, format!("{record}\n{trailing}\n")).unwrap();
    json!({"session_id":"private","transcript_path":path,"cost":{"total_api_duration_ms":5555},
        "rate_limits":{"five_hour":{"used_percentage":second,"resets_at":4102444800_i64,"ignore":"private"},
        "seven_day":null},"cwd":"private"}).to_string()
}

fn save(lab: &Lab, body: &str) {
    let mut child = lab
        .corral()
        .arg("__quota-save")
        .env("CORRAL_INSTANCE", "test")
        .env("CORRAL_EVENTS", lab.root().join("events"))
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(body.as_bytes())
        .unwrap();
    assert!(child.wait().unwrap().success());
}

fn start_event(t: f64) -> String {
    format!(
        "{}\n",
        json!({"v":1,"ev":"SessionStart","t":t,"inst":"test","session_id":"private"})
    )
}

#[test]
fn claude_requires_a_reply_after_the_latest_session_start() {
    let lab = Lab::new();
    let events = lab.root().join("events");
    let body = status_input(&lab, 2);
    for boundary in [1704067203.0, 1704067202.123] {
        fs::write(&events, start_event(1704067200.0) + &start_event(boundary)).unwrap();
        save(&lab, &body);
        assert_eq!(lab.quota()["providers"][0]["windows"], json!([]));
    }
    fs::remove_file(&events).unwrap();
    save(&lab, &body);
    assert_eq!(lab.quota()["providers"][0]["windows"], json!([]));
    fs::write(&events, start_event(1704067201.0)).unwrap();
    save(&lab, &body);
    assert_eq!(
        lab.quota()["providers"][0]["windows"][0]["at"],
        1704067202.123
    );
}

#[test]
fn claude_background_session_start_does_not_hide_the_current_session() {
    let lab = Lab::new();
    save(&lab, &status_input(&lab, 1));
    let background = start_event(1704067201.5).replace("private", "background");
    fs::write(
        lab.root().join("events"),
        start_event(1704067200.0) + &background,
    )
    .unwrap();
    save(&lab, &status_input(&lab, 2));
    assert_eq!(
        lab.quota()["providers"][0]["windows"][0]["used_percent"],
        2.0
    );
}

#[test]
fn claude_skips_interrupted_replies_and_errors_except_429() {
    let lab = Lab::new();
    save(&lab, &status_input(&lab, 1));
    let sample = || lab.quota()["providers"][0]["windows"][0].clone();
    let first = sample();
    assert_eq!(first["at"], 1704067201.123);
    let body = status_input(&lab, 2);
    let path = lab.root().join("sample-2.jsonl");
    for status in [None, Some(400), Some(429)] {
        let mut msg = json!({"type":"assistant","sessionId":"private","timestamp":"2024-01-01T00:00:02.123Z","message":{"stop_reason":null}});
        if let Some(code) = status {
            msg["isApiErrorMessage"] = json!(true);
            msg["apiErrorStatus"] = json!(code);
            msg["message"] = json!({"model":"<synthetic>","stop_reason":"end_turn"});
        }
        fs::write(&path, format!("{msg}\n")).unwrap();
        save(&lab, &body);
        if status == Some(429) {
            assert_eq!(sample()["at"], 1704067202.123);
            assert_eq!(sample()["used_percent"], 2.0);
        } else {
            assert_eq!(sample(), first, "{status:?}");
        }
    }
}

#[test]
fn claude_abandons_a_busy_cache_lock() {
    let lab = Lab::new();
    // Keep first launch checks by the OS outside the lock deadline measurement.
    save(&lab, "{}");
    let dir = lab.root().join("pens/.quota");
    fs::create_dir_all(&dir).unwrap();
    let lock = fs::File::open(&dir).unwrap();
    lock.lock().unwrap();
    let body = status_input(&lab, 1);
    thread::scope(|s| {
        s.spawn(move || {
            thread::sleep(Duration::from_millis(850));
            drop(lock);
        });
        let start = Instant::now();
        save(&lab, &body);
        assert!(start.elapsed() < Duration::from_millis(600));
    });
    assert!(!dir.join("claude.json").exists());
}

#[test]
fn claude_status_line_neither_waits_for_nor_leaves_a_stuck_helper() {
    let lab = Lab::new();
    lab.config("cfg/settings.json", "/bin/cat");
    let settings = lab.settings(&[]);
    let command = settings["statusLine"]["command"].as_str().unwrap();
    fs::remove_file(lab.root().join("pens/.runtime/helper")).unwrap();
    lab.program(
        "pens/.runtime/helper",
        r#"echo $$ > "$HOME/stuck"
echo unexpected
exec /bin/sleep 4"#,
    );
    let start = Instant::now();
    assert_eq!(render(&lab, command, "{}\n", 0), b"{}\n");
    assert!(start.elapsed() < Duration::from_secs(1));
    wait_until(2, || {
        fs::read_to_string(lab.root().join("stuck"))
            .ok()
            .and_then(|s| s.trim().parse::<i32>().ok())
            .is_some_and(|pid| unsafe { libc::kill(pid, 0) } == -1)
    });
}

#[test]
fn claude_concurrent_replies_and_idle_redraws_keep_the_newest_reply_time() {
    let lab = Lab::new();
    lab.config("cfg/settings.json", "/bin/cat");
    let settings = lab.settings(&[]);
    let command = settings["statusLine"]["command"].as_str().unwrap();
    let bodies: Vec<_> = (1..=12).map(|s| status_input(&lab, s)).collect();
    thread::scope(|scope| {
        for body in &bodies {
            let lab = &lab;
            scope.spawn(move || assert_eq!(render(lab, command, body, 0), body.as_bytes()));
        }
    });
    let expected = json!({"name":"claude","reason":null,"windows":[
        {"id":"five_hour","group":null,"minutes":300,"used_percent":12.0,"resets_at":4102444800_i64,"at":1704067212.123}
    ]});
    wait_until(3, || lab.quota()["providers"][0] == expected);
    assert_eq!(lab.quota()["providers"][0], expected);
    for body in [&bodies[0], &bodies[11]] {
        save(&lab, body);
        assert_eq!(lab.quota()["providers"][0], expected);
    }
    let dir = lab.root().join("pens/.quota");
    assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        let text = fs::read_to_string(path).unwrap();
        for forbidden in [
            "private", "cost", "5555", "sample-", "session", "cwd", "ignore",
        ] {
            assert!(!text.contains(forbidden));
        }
    }
    assert_eq!(
        serde_json::from_slice::<Value>(&lab.corral().arg("ls").output().unwrap().stdout).unwrap()
            ["agents"],
        json!([])
    );
    assert_eq!(lab.quota()["providers"][0], expected);
    fs::write(dir.join("claude.json"), "oops").unwrap();
    assert_eq!(lab.quota()["providers"][0]["reason"], "failed");
}

fn wait_until(seconds: u64, mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !check() {
        assert!(Instant::now() < deadline, "timed out");
        thread::sleep(Duration::from_millis(30));
    }
}

#[test]
fn future_claude_cache_does_not_block_a_new_reply() {
    let lab = Lab::new();
    let dir = lab.root().join("pens/.quota");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("claude.json"),
        json!({"at":4102444800.0,"limits":{
            "five_hour":{"used_percentage":77.0,"resets_at":4102445800_i64}
        }})
        .to_string(),
    )
    .unwrap();
    let old = lab.quota();
    save(&lab, &status_input(&lab, 2));
    // An idle session may redraw a pre-clock-change reply after the fresh save.
    let redraw = status_input(&lab, 3);
    let path = lab.root().join("sample-3.jsonl");
    let text = fs::read_to_string(&path).unwrap().replace("2024-", "2100-");
    fs::write(path, text).unwrap();
    save(&lab, &redraw);
    assert_eq!(
        lab.quota()["providers"][0]["windows"][0]["at"],
        1704067202.123
    );
    assert!(old["providers"][0]["windows"][0]["used_percent"].is_null());
    assert!(old["providers"][0]["windows"][0]["resets_at"].is_null());
}

#[test]
fn future_agy_cache_is_expired_and_refreshed() {
    let lab = Lab::new();
    let dir = lab.root().join("pens/.quota");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("agy.json"),
        json!({"checked":4102444800.0,"windows":[
            {"id":"bucket","group":"Models","minutes":300,"at":4102444800.0,
             "used_percent":77.0,"resets_at":4102445800_i64}
        ]})
        .to_string(),
    )
    .unwrap();
    lab.program("agy",r#"echo '{"command":{"data":{"groups":[{"name":"Models","buckets":[{"id":"bucket","window":"5h","remaining_fraction":0.5}]}]}}}'"#);
    let old = lab.quota();
    wait_until(3, || {
        lab.quota()["providers"][2]["windows"][0]["used_percent"] == 50.0
    });
    assert!(old["providers"][2]["windows"][0]["used_percent"].is_null());
    assert!(old["providers"][2]["windows"][0]["resets_at"].is_null());
}

#[test]
fn agy_refreshes_once_in_background_and_returns_cached_samples() {
    let lab = Lab::new();
    lab.program(
        "agy",
        r#"
[ "$*" = "usage --json" ] || exit 3
echo called >> "$HOME/calls"
while [ ! -f "$HOME/go" ]; do /bin/sleep 0.03; done
echo private >&2
/bin/cat "$HOME/reply"
"#,
    );
    fs::write(lab.root().join("reply"),json!({"private":"private","command":{"data":{"groups":[
        {"name":"Models","buckets":[
            {"id":"m-week","window":"weekly","remaining_fraction":0.81,"reset_time":"2100-01-01T00:00:00Z"},
            {"id":"m-short","window":"3h","remaining_fraction":0.25},
            {"id":"m-other","window":"new","reset_time":"2100-01-01T08:00:00.123456+08:00"}
        ]},
        {"name":"More","buckets":[{"id":"old","window":"5h","remaining_fraction":0.0,"reset_time":"2000-01-01T00:00:00Z"}]}
    ]}}}).to_string()).unwrap();
    let start = Instant::now();
    let first = lab.quota();
    assert!(start.elapsed() < Duration::from_secs(3));
    assert_eq!(first["providers"][2]["reason"], "no_data");
    let calls = lab.root().join("calls");
    wait_until(4, || calls.is_file());
    for _ in 0..3 {
        assert_eq!(lab.quota()["providers"][2]["reason"], "no_data");
    }
    fs::write(lab.root().join("go"), "").unwrap();
    wait_until(4, || {
        lab.quota()["providers"][2]["windows"]
            .as_array()
            .unwrap()
            .len()
            == 4
    });
    let next = lab.quota();
    let w = &next["providers"][2];
    let at = w["windows"][0]["at"].as_f64().unwrap();
    assert!(first["now"].as_f64().unwrap() <= at && at <= next["now"].as_f64().unwrap());
    assert_eq!(
        w,
        &json!({"name":"agy","reason":null,"windows":[
            {"id":"m-week","group":"Models","minutes":10080,"used_percent":19.0,"resets_at":4102444800_i64,"at":at},
            {"id":"m-short","group":"Models","minutes":180,"used_percent":75.0,"resets_at":null,"at":at},
            {"id":"m-other","group":"Models","minutes":null,"used_percent":null,"resets_at":4102444800_i64,"at":at},
            {"id":"old","group":"More","minutes":300,"used_percent":null,"resets_at":null,"at":at}
        ]})
    );
    assert_eq!(fs::read_to_string(&calls).unwrap(), "called\n");
    let cache = lab.root().join("pens/.quota/agy.json");
    let text = fs::read_to_string(&cache).unwrap();
    assert!(!text.contains("private"));
    assert_eq!(
        cache.metadata().unwrap().permissions().mode() & 0o777,
        0o600
    );
    let mut value: Value = serde_json::from_str(&text).unwrap();
    value["checked"] = json!(at - 601.0);
    fs::write(&cache, value.to_string()).unwrap();
    fs::write(lab.root().join("reply"), "invalid").unwrap();
    assert_eq!(&lab.quota()["providers"][2], w);
    wait_until(4, || {
        fs::read_to_string(&calls).unwrap() == "called\ncalled\n"
    });
    wait_until(4, || {
        serde_json::from_slice::<Value>(&fs::read(&cache).unwrap()).unwrap()["checked"]
            .as_f64()
            .unwrap()
            > at
    });
    assert_eq!(&lab.quota()["providers"][2], w);
    fs::remove_file(lab.root().join("agy")).unwrap();
    assert_eq!(lab.quota()["providers"][2]["reason"], "not_installed");
}

#[test]
fn agy_reaps_leftover_group_members_on_success_and_failure() {
    for status in [0, 1] {
        let lab = Lab::new();
        lab.program(
            "agy",
            &format!(
                r#"
/bin/sleep 10 </dev/null >/dev/null 2>&1 &
echo $! > "$HOME/child"
echo '{{"command":{{"data":{{"groups":[]}}}}}}'
exit {status}"#
            ),
        );
        lab.quota();
        wait_until(4, || lab.root().join("pens/.quota/agy.json").is_file());
        let pid = fs::read_to_string(lab.root().join("child"))
            .unwrap()
            .trim()
            .parse::<i32>()
            .unwrap();
        let until = Instant::now() + Duration::from_secs(1);
        while unsafe { libc::kill(pid, 0) } == 0 {
            if Instant::now() >= until {
                unsafe { libc::kill(pid, libc::SIGKILL) };
                panic!("agy exit {status} left its child running");
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
}

#[test]
fn agy_timeout_and_failures_back_off_even_without_data() {
    for (action, timeout) in [
        ("exit 1", 4),
        ("echo invalid", 4),
        ("exec /bin/sleep 60", 25),
    ] {
        let lab = Lab::new();
        lab.program("agy", &format!("echo $$ >> \"$HOME/calls\"\n{action}"));
        assert_eq!(lab.quota()["providers"][2]["reason"], "no_data");
        let cache = lab.root().join("pens/.quota/agy.json");
        wait_until(timeout, || cache.is_file());
        for _ in 0..3 {
            assert_eq!(lab.quota()["providers"][2]["reason"], "failed");
        }
        thread::sleep(Duration::from_millis(150));
        let calls = fs::read_to_string(lab.root().join("calls")).unwrap();
        assert_eq!(calls.lines().count(), 1);
        let pid = calls.trim().parse::<i32>().unwrap();
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
    }
}
