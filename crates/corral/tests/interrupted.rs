//! Interrupted turns must not look like completed delegated work.
mod common;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    process::{Command, Output, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct Lab(tempfile::TempDir);
impl Lab {
    fn new() -> Self {
        Self::with_kind("claude")
    }
    fn with_kind(kind: &str) -> Self {
        let lab = Self(tempfile::tempdir_in("/tmp").unwrap());
        common::copy_exe(env!("CARGO_BIN_EXE_corral"), lab.0.path().join("corral"));
        let agent = lab.0.path().join(kind);
        fs::write(&agent, "#!/bin/sh\nexec /bin/cat\n").unwrap();
        fs::set_permissions(&agent, fs::Permissions::from_mode(0o700)).unwrap();
        lab.json(&[
            "start",
            "test/work",
            "--cwd",
            "/tmp",
            "--",
            agent.to_str().unwrap(),
        ]);
        lab.json(&["start", "test/controller", "--", "/bin/cat"]);
        lab.event("SessionStart", json!({"cwd":"/tmp","has_transcript":true}));
        lab.event("UserPromptSubmit", json!({"prompt":"first"}));
        lab.event("Stop", json!({"last_assistant_message":"previous reply"}));
        lab
    }
    fn out(&self, args: &[&str]) -> Output {
        Command::new(self.0.path().join("corral"))
            .args(args)
            .env("HOME", self.0.path())
            .env("CORRAL_HOME", self.0.path().join("pens"))
            .env("SHELL", "/bin/sh")
            .env_remove("CODEX_SANDBOX")
            .output()
            .unwrap()
    }
    fn json(&self, args: &[&str]) -> Value {
        let out = self.out(args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
    fn event(&self, ev: &str, extra: Value) {
        let instance = self.json(&["status", "test/work"])["instance"].clone();
        let mut e = json!({"v":1,"inst":instance,"session_id":"main","ev":ev,"t":SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64()});
        e.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        writeln!(
            fs::OpenOptions::new()
                .append(true)
                .open(self.0.path().join("pens/test/work/events"))
                .unwrap(),
            "{e}"
        )
        .unwrap();
    }
    fn interrupt(&self) {
        self.event("UserPromptSubmit", json!({"prompt":"second"}));
        self.event("Interrupt", json!({}));
    }
    fn hook(&self, event: &str, body: Value) {
        let instance = self.json(&["status", "test/work"])["instance"].clone();
        let mut hook = Command::new(self.0.path().join("corral"))
            .args(["__hook", event])
            .env("HOME", self.0.path())
            .env("CORRAL_HOME", self.0.path().join("pens"))
            .env("CORRAL_EVENTS", self.0.path().join("pens/test/work/events"))
            .env("CORRAL_INSTANCE", instance.as_str().unwrap())
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(hook.stdin.take().unwrap(), "{body}").unwrap();
        assert!(hook.wait().unwrap().success());
    }
    fn transcript_turn(&self) {
        self.hook(
            "UserPromptSubmit",
            json!({
                "session_id":"main", "prompt":"second",
                "transcript_path":self.0.path().join("transcript.jsonl")
            }),
        );
        self.event(
            "UserPromptSubmit",
            json!({"prompt":"second", "t":1704067200.0}),
        );
    }
    fn transcript(&self, text: &str, timestamp: &str) {
        fs::write(
            self.0.path().join("transcript.jsonl"),
            format!(
                "{}\n",
                json!({
                    "type":"user", "sessionId":"main", "timestamp":timestamp,
                    "message":{"role":"user", "content":[{"type":"text", "text":text}]}
                })
            ),
        )
        .unwrap();
    }
    fn pi_event(&self, ev: &str, body: Value, idle: bool) {
        self.event(
            ev,
            json!({"v":2,"adapter":"pi","cwd":"/tmp","has_ui":true,"idle":idle,"event":body}),
        );
    }
    fn omp_event(&self, ev: &str, body: Value) {
        self.event(
            ev,
            json!({"v":2,"adapter":"omp","cwd":"/tmp","has_ui":true,"event":body}),
        );
    }
    fn reminder(&self, timeout: &str) -> String {
        self.json(&[
            "send",
            "test/controller",
            "work-ended",
            "--after",
            "test/work",
            "--timeout",
            timeout,
        ])["request_id"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    fn record(&self, id: &str) -> Value {
        self.json(&["after", "test/controller", "--request-id", id])["records"][0].clone()
    }
    fn delivered(&self, id: &str) -> Value {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let r = self.record(id);
            if r["phase"] == "sent" {
                return r;
            }
            assert!(Instant::now() < deadline, "{r}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[test]
fn claude_failure_is_redacted_before_storage_and_cleared_on_input() {
    let lab = Lab::new();
    lab.event("UserPromptSubmit", json!({"prompt":"second"}));
    lab.hook("StopFailure", json!({"session_id":"main","error":"billing_error",
        "last_assistant_message":format!("sk-testToken Bearer abc.def-12 https://api.test/a?key=private 0123456789abcdef0123456789abcdef {}\nprivate second line", "错".repeat(250))}));
    let st = lab.json(&["status", "test/work"]);
    let prefix = "[已隐去] [已隐去] https://api.test/a [已隐去] ";
    let message = format!("{prefix}{}", "错".repeat(200 - prefix.chars().count()));
    assert_eq!(
        st["failure"],
        json!({"at":st["last_event_at"],"category":"limit","message":message,"truncated":true})
    );
    let reply = lab.json(&["reply", "test/work"]);
    assert_eq!(reply["text"], "previous reply");
    assert_eq!(reply["failure"], st["failure"]);
    for file in ["events", "cursor"] {
        let data = fs::read_to_string(lab.0.path().join("pens/test/work").join(file)).unwrap();
        for secret in [
            "testToken",
            "abc.def",
            "private second",
            "?key=",
            "0123456789abcdef",
        ] {
            assert!(!data.contains(secret), "{file}: {secret}");
        }
    }
    lab.event("UserPromptSubmit", json!({"prompt":"third"}));
    assert_eq!(
        lab.json(&["status", "test/work"]).get("failure"),
        Some(&Value::Null)
    );
    lab.event("Stop", json!({"last_assistant_message":"ok"}));
    assert!(lab.json(&["reply", "test/work"]).get("failure").is_none());
    lab.event("UserPromptSubmit", json!({"prompt":"fourth"}));
    lab.hook("StopFailure", json!({"session_id":"main","error":"authentication_failed","last_assistant_message":"invalid key\nmore"}));
    assert_eq!(
        lab.json(&["status", "test/work"])["failure"]["message"],
        "invalid key"
    );
    lab.event(
        "SessionStart",
        json!({"session_id":"next","cwd":"/tmp","has_transcript":true}),
    );
    assert!(lab.json(&["status", "test/work"])["failure"].is_null());
    for (error, category) in [
        ("overloaded", "server"),
        ("cloud_credential_error", "auth"),
        ("account_on_hold", "auth"),
        ("rate_limit", "limit"),
        ("invalid_request", "request"),
    ] {
        lab.event("UserPromptSubmit", json!({"session_id":"next"}));
        lab.hook("StopFailure", json!({"session_id":"next","error":error}));
        let st = lab.json(&["status", "test/work"]);
        assert_eq!(st["failure"]["category"], category, "{error}");
        assert!(st["failure"]["message"].is_null());
    }
}

#[test]
fn claude_ignores_child_failure_while_main_is_working() {
    let lab = Lab::new();
    lab.event("UserPromptSubmit", json!({}));
    lab.hook(
        "StopFailure",
        json!({"session_id":"main","agent_id":"child","error":"rate_limit"}),
    );
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["state"], "working");
    assert_eq!(st["last_event"], "UserPromptSubmit");
    assert!(st["failure"].is_null());
}

#[test]
fn claude_ignores_child_failure_after_normal_stop() {
    let lab = Lab::new();
    lab.hook(
        "StopFailure",
        json!({"session_id":"main","agent_id":"child","error":"rate_limit"}),
    );
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["state"], "idle");
    assert_eq!(st["last_event"], "Stop");
    assert!(st["failure"].is_null());
    assert!(lab.json(&["reply", "test/work"]).get("failure").is_none());
}

#[test]
fn claude_accepts_new_helper_failure_after_a_stop_hook_continues_without_tools() {
    let lab = Lab::new();
    lab.hook(
        "StopFailure",
        json!({"session_id":"main","error":"rate_limit"}),
    );
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["state"], "idle");
    assert_eq!(st["last_event"], "StopFailure");
    assert_eq!(st["failure"]["category"], "limit");
}

#[test]
fn claude_ignores_old_helper_failure_only_when_idle_and_closed() {
    let lab = Lab::new();
    lab.event(
        "StopFailure",
        json!({"last_assistant_message":"rate limit"}),
    );
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["last_event"], "Stop");
    assert!(st["failure"].is_null());

    lab.event("Stop", json!({"background_running":0}));
    lab.event("UserPromptSubmit", json!({}));
    lab.event("Notification", json!({"notification_type":"idle_prompt"}));
    assert_eq!(lab.json(&["status", "test/work"])["state"], "idle");
    lab.event(
        "StopFailure",
        json!({"last_assistant_message":"billing error sk-demo"}),
    );
    let failed = lab.json(&["status", "test/work"]);
    assert_eq!(failed["failure"]["category"], "limit");
    assert_eq!(failed["failure"]["message"], "billing error [已隐去]");
    lab.event(
        "StopFailure",
        json!({"last_assistant_message":"server error"}),
    );
    let late = lab.json(&["status", "test/work"]);
    assert_eq!(late["last_event_at"], failed["last_event_at"]);
    assert_eq!(late["failure"], failed["failure"]);
}

#[test]
fn claude_failure_is_only_public_while_idle() {
    let lab = Lab::new();
    lab.event("Stop", json!({"background_running":0}));
    lab.event("UserPromptSubmit", json!({}));
    lab.hook(
        "StopFailure",
        json!({"session_id":"main","error":"billing_error"}),
    );
    let failure = lab.json(&["status", "test/work"])["failure"].clone();
    assert_eq!(failure["category"], "limit");
    for (ev, state) in [("PreToolUse", "working"), ("PermissionRequest", "blocked")] {
        lab.event(ev, json!({"tool_name":"Bash"}));
        let st = lab.json(&["status", "test/work"]);
        assert_eq!(st["state"], state);
        assert_eq!(st.get("failure"), Some(&Value::Null));
        assert!(lab.json(&["reply", "test/work"]).get("failure").is_none());
        let wait = if state == "working" {
            let out = lab.out(&["wait", "test/work", "--timeout", "0.2"]);
            assert_eq!(out.status.code(), Some(4));
            serde_json::from_slice(&out.stdout).unwrap()
        } else {
            lab.json(&["wait", "test/work", "--timeout", "3"])
        };
        assert_eq!(wait["state"], state);
        assert_eq!(wait.get("failure"), Some(&Value::Null));
    }
    lab.event("PostToolUse", json!({}));
    lab.event("Notification", json!({"notification_type":"idle_prompt"}));
    assert_eq!(lab.json(&["status", "test/work"])["failure"], failure);
}

#[test]
fn claude_failure_strips_url_credentials_queries_and_fragments() {
    check_redaction(
        "https://alice:hunter2pw@proxy.corp.test/v1 http://user:p4ss@10.0.0.1:8080 socks5://bob:s3cret@127.0.0.1:1080 wss://api.test/v1?api_key=shortkey123 https://api.test/cb#access_token=short-frag-123",
        "https://proxy.corp.test/v1 http://10.0.0.1:8080 socks5://127.0.0.1:1080 wss://api.test/v1 https://api.test/cb",
        &[
            "alice:",
            "hunter2pw",
            "user:p4ss",
            "bob:s3cret",
            "shortkey123",
            "short-frag-123",
        ],
    );
}

#[test]
fn claude_failure_redacts_joined_credential_names_but_keeps_max_tokens() {
    check_redaction(
        r#"apiKey=shortKey "accessToken":"shortToken" clientSecret: shortSecret max_tokens: 5000"#,
        r#"apiKey=[已隐去] "accessToken":[已隐去] clientSecret: [已隐去] max_tokens: 5000"#,
        &["shortKey", "shortToken", "shortSecret"],
    );
}

#[test]
fn claude_failure_redacts_short_secrets() {
    check_redaction(
        r#"key: Bearer "quotedValue" password="firstPart secondPart""#,
        "key: [已隐去] password=[已隐去]",
        &["quotedValue", "firstPart", "secondPart"],
    );
    let aws = format!("AKIA{}", "X".repeat(16));
    let gitlab = format!("glpat-{}", "y".repeat(20));
    check_redaction(
        &format!(
            "api_key=abcd1234efgh5678 x-api-key: hiddenKey token: demoToken secret=demoSecret password=demoPass Authorization: Basic YTpi {aws} {gitlab}"
        ),
        "api_key=[已隐去] x-api-key: [已隐去] token: [已隐去] secret=[已隐去] password=[已隐去] Authorization: [已隐去] [已隐去] [已隐去]",
        &[
            "abcd1234efgh5678",
            "hiddenKey",
            "demoToken",
            "demoSecret",
            "demoPass",
            "YTpi",
            &aws,
            &gitlab,
        ],
    );
}

fn check_redaction(message: &str, clean: &str, secrets: &[&str]) {
    let lab = Lab::new();
    lab.event("UserPromptSubmit", json!({}));
    lab.hook(
        "StopFailure",
        json!({"session_id":"main","error":"server_error","last_assistant_message":message}),
    );
    for args in [
        &["status", "test/work"][..],
        &["wait", "test/work", "--timeout", "3"],
        &["reply", "test/work"],
    ] {
        assert_eq!(lab.json(args)["failure"]["message"], clean, "{args:?}");
    }
    for file in ["events", "cursor"] {
        let data = fs::read_to_string(lab.0.path().join("pens/test/work").join(file)).unwrap();
        for secret in secrets {
            assert!(!data.contains(secret), "{file}: {secret}");
        }
    }
}

#[test]
fn codex_failure_ends_wait_and_delivers_the_reminder_only_for_this_turn() {
    let lab = Lab::with_kind("codex");
    lab.transcript_turn();
    let path = lab.0.path().join("transcript.jsonl");
    let header = json!({"type":"session_meta","payload":{"id":"main","session_id":"main"}});
    let end = json!({"timestamp":"2024-01-01T00:00:01.123Z","type":"event_msg",
        "payload":{"type":"task_complete","turn_id":"turn","error":{"message":"refused sk-fake123",
        "codex_error_info":{"http_connection_failed":{"http_status_code":401}}}}});
    for text in [
        format!("{header}\n{end}"),
        format!("{header}\n{end}\n{{\"type\":"),
        format!("{header}\n{end}\n").replace("main", "other"),
        format!("{header}\n{end}\n").replace("01.123Z", "00.000Z"),
        format!("{header}\n{end}\n").replace("task_complete", "error"),
        format!("{header}\n{end}\n").replace("\"error\":", "\"no_error\":"),
    ] {
        fs::write(&path, text).unwrap();
        assert_eq!(lab.json(&["status", "test/work"])["state"], "working");
    }
    let id = lab.reminder("15");
    fs::write(&path, format!("{header}\n{}\n{end}\n", "x".repeat(100_000))).unwrap();
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["state"], "idle");
    assert_eq!(st["last_event"], "StopFailure");
    assert_eq!(
        st["failure"],
        json!({"category":"auth","message":"refused [已隐去]","truncated":false,"at":1704067201.123})
    );
    let wait = lab.json(&["wait", "test/work", "--timeout", "3"]);
    assert_eq!(wait["result"], "idle");
    assert_eq!(wait["failure"], st["failure"]);
    assert_eq!(lab.delivered(&id)["wait_result"]["result"], "idle");
    let history = lab.json(&["history"]);
    assert!(history.to_string().contains("StopFailure"));
    assert!(!history.to_string().contains("refused"));
    lab.event("UserPromptSubmit", json!({"prompt":"again"}));
    let next = lab.json(&["status", "test/work"]);
    assert_eq!(next["state"], "working");
    assert!(next["failure"].is_null());
    lab.event("Interrupt", json!({}));
    assert!(lab.json(&["status", "test/work"])["failure"].is_null());
}

#[test]
fn codex_failure_follows_session_start_but_not_child_tool_paths() {
    let lab = Lab::with_kind("codex");
    // Reverting a prompt reloads the same session with a new rollout file.
    lab.hook(
        "SessionStart",
        json!({"session_id":"main","cwd":"/tmp","transcript_path":lab.0.path().join("before-revert.jsonl")}),
    );
    for session in ["main", "next"] {
        let path = lab.0.path().join(format!("{session}.jsonl"));
        lab.hook(
            "SessionStart",
            json!({"session_id":session,"cwd":"/tmp","transcript_path":path}),
        );
        lab.event(
            "UserPromptSubmit",
            json!({"session_id":session,"t":1704067200.0}),
        );
        // Older helpers did not keep agent_id on a child's tool hooks.
        lab.event(
            "PostToolUse",
            json!({"session_id":session,"transcript_path":lab.0.path().join("child.jsonl")}),
        );
        let id = lab.reminder("15");
        codex_failed_turn(&path, session, "2024-01-01T00:00:01.123Z");
        let st = lab.json(&["status", "test/work"]);
        assert_eq!(st["state"], "idle", "{session}");
        assert_eq!(st["failure"]["category"], "server");
        assert_eq!(
            lab.json(&["wait", "test/work", "--timeout", "3"])["result"],
            "idle"
        );
        assert_eq!(lab.delivered(&id)["wait_result"]["result"], "idle");
    }
}

fn codex_failed_turn(path: &std::path::Path, session: &str, timestamp: &str) {
    let header = json!({"type":"session_meta","payload":{"id":session}});
    let end = json!({"timestamp":timestamp,"type":"event_msg",
        "payload":{"type":"task_complete","error":{"codex_error_info":"internal_server_error"}}});
    fs::write(path, format!("{header}\n{end}\n")).unwrap();
}

#[test]
fn codex_failure_is_rechecked_after_late_tool_hooks_without_approval() {
    let lab = Lab::with_kind("codex");
    lab.transcript_turn();
    codex_failed_turn(
        &lab.0.path().join("transcript.jsonl"),
        "main",
        "2024-01-01T00:00:01.123Z",
    );
    let first = lab.json(&["status", "test/work"]);
    assert_eq!(first["last_event"], "StopFailure");
    for ev in ["PreToolUse", "PostToolUse"] {
        lab.event(ev, json!({"tool_name":"Bash"}));
        let st = lab.json(&["status", "test/work"]);
        assert_eq!(st["state"], "idle", "{ev}");
        assert_eq!(st["last_event"], "StopFailure");
        assert_eq!(st["failure"], first["failure"]);
    }
}

fn assert_codex_send_refused(lab: &Lab, state: &str, event: &str) {
    let st = lab.json(&["status", "test/work"]);
    let send = lab.out(&["send", "test/work", "must-not-reach-cat", "--timeout", "1"]);
    let read = lab.out(&["read", "test/work"]);
    assert!(read.status.success());
    assert!(!String::from_utf8_lossy(&read.stdout).contains("must-not-reach-cat"));
    assert_eq!(st["state"], state);
    assert_eq!(st["last_event"], event);
    assert_eq!(st.get("failure"), Some(&Value::Null));
    assert_eq!(send.status.code(), Some(7));
    assert_eq!(
        serde_json::from_slice::<Value>(&send.stdout).unwrap()["error"],
        "not_idle"
    );
}

fn codex_permission_after_failure(tool_event: &str) {
    let lab = Lab::with_kind("codex");
    lab.transcript_turn();
    codex_failed_turn(
        &lab.0.path().join("transcript.jsonl"),
        "main",
        "2024-01-01T00:00:01.123Z",
    );
    assert_eq!(
        lab.json(&["status", "test/work"])["last_event"],
        "StopFailure"
    );
    lab.event("PermissionRequest", json!({"tool_name":"Bash"}));
    assert_codex_send_refused(&lab, "blocked", "PermissionRequest");
    let wait = lab.json(&["wait", "test/work", "--timeout", "3"]);
    assert_eq!(wait["result"], "blocked");
    assert_eq!(wait["state"], "blocked");
    assert_eq!(wait["last_event"], "PermissionRequest");
    assert_eq!(wait.get("failure"), Some(&Value::Null));
    // Another child can use a tool while the approval is still pending.
    lab.event(tool_event, json!({"tool_name":"Bash"}));
    assert_codex_send_refused(&lab, "working", tool_event);
}

#[test]
fn codex_pre_tool_after_permission_cannot_restore_an_earlier_failure() {
    codex_permission_after_failure("PreToolUse");
}

#[test]
fn codex_post_tool_after_permission_cannot_restore_an_earlier_failure() {
    codex_permission_after_failure("PostToolUse");
}

#[test]
fn codex_ignores_failure_after_permission_until_new_input() {
    let lab = Lab::with_kind("codex");
    lab.transcript_turn();
    let path = lab.0.path().join("transcript.jsonl");
    lab.event(
        "PermissionRequest",
        json!({"tool_name":"Bash","t":1704067201.0}),
    );
    codex_failed_turn(&path, "main", "2024-01-01T00:00:01.123Z");
    assert_codex_send_refused(&lab, "blocked", "PermissionRequest");

    lab.event(
        "UserPromptSubmit",
        json!({"prompt":"again","t":1704067202.0}),
    );
    assert_eq!(lab.json(&["status", "test/work"])["state"], "working");
    codex_failed_turn(&path, "main", "2024-01-01T00:00:03.123Z");
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["state"], "idle");
    assert_eq!(st["last_event"], "StopFailure");
    assert_eq!(st["failure"]["at"], 1704067203.123);
}

#[test]
fn codex_permission_does_not_follow_a_main_session_switch() {
    let lab = Lab::with_kind("codex");
    lab.transcript_turn();
    lab.event(
        "PermissionRequest",
        json!({"tool_name":"Bash","t":1704067201.123}),
    );
    codex_failed_turn(
        &lab.0.path().join("transcript.jsonl"),
        "main",
        "2024-01-01T00:00:01.123Z",
    );
    assert_codex_send_refused(&lab, "blocked", "PermissionRequest");

    let path = lab.0.path().join("next.jsonl");
    lab.hook(
        "SessionStart",
        json!({"session_id":"next","cwd":"/tmp","transcript_path":path}),
    );
    lab.event(
        "PreToolUse",
        json!({"session_id":"next","tool_name":"Bash"}),
    );
    codex_failed_turn(&path, "next", "2024-01-01T00:00:03.123Z");
    assert_eq!(
        lab.json(&["status", "test/work"])["last_event"],
        "StopFailure"
    );
}

#[test]
fn codex_failure_is_visible_to_history_before_status_and_cached_without_secrets() {
    let lab = Lab::with_kind("codex");
    lab.transcript_turn();
    let path = lab.0.path().join("transcript.jsonl");
    let header = json!({"type":"session_meta","payload":{"id":"main"}});
    for (code, text, category) in [
        (
            json!("usage_limit_exceeded"),
            "failed sk-testSecret",
            "limit",
        ),
        (json!("internal_server_error"), "failed", "server"),
        (json!("flex_unavailable"), "failed", "server"),
        (json!("policy_capacity_unavailable"), "failed", "server"),
        (json!("rate_limit_exceeded"), "failed", "limit"),
        (
            json!({"http_connection_failed":{"http_status_code":null}}),
            "failed",
            "network",
        ),
        (
            json!({"response_stream_disconnected":{"http_status_code":503}}),
            "failed",
            "server",
        ),
        (
            json!("other"),
            "stream disconnected before completion: error sending request",
            "network",
        ),
    ] {
        let end = json!({"timestamp":"2024-01-01T00:00:02.000Z","type":"event_msg","payload":{
            "type":"task_complete","error":{"codex_error_info":code,"message":text}}});
        fs::write(&path, format!("{header}\n{end}\n")).unwrap();
        let history = lab.json(&["history"]);
        let run = history["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == "test/work")
            .unwrap();
        let last = run["segments"].as_array().unwrap().last().unwrap();
        assert_eq!(last["event"], "StopFailure");
        assert!(last.get("failure").is_none());
        let cursor = fs::read_to_string(lab.0.path().join("pens/test/work/cursor")).unwrap();
        assert!(!cursor.contains("testSecret"));
        assert_eq!(
            lab.json(&["status", "test/work"])["failure"]["category"],
            category
        );
        fs::remove_file(&path).unwrap();
        lab.transcript_turn();
    }
}

#[test]
fn pi_failure_waits_for_settlement_and_the_last_assistant() {
    let lab = Lab::with_kind("pi");
    let message = json!({"message":{"role":"assistant","stopReason":"error","errorMessage":"Connection timed out","content":[]}});
    for finish in ["StopFailure", "Interrupt", "Stop"] {
        lab.pi_event("before_agent_start", json!({"prompt":"try"}), true);
        lab.pi_event("message_end", message.clone(), false);
        let st = lab.json(&["status", "test/work"]);
        assert_eq!(st["state"], "working");
        assert!(st["failure"].is_null());
        if finish == "Stop" {
            lab.pi_event("message_end",json!({"message":{"role":"assistant","stopReason":"stop","content":[{"type":"text","text":"ok"}]}}),false);
        }
        lab.pi_event(
            "agent_settled",
            json!({"aborted":finish=="Interrupt"}),
            true,
        );
        let st = lab.json(&["status", "test/work"]);
        assert_eq!(st["last_event"], finish);
        if finish == "StopFailure" {
            assert_eq!(st["failure"]["category"], "network");
            assert_eq!(st["failure"]["message"], "Connection timed out");
        } else {
            assert!(st["failure"].is_null());
        }
    }
}

#[test]
fn omp_failure_excludes_automatic_continuation_and_replays_old_cursors() {
    let lab = Lab::with_kind("omp");
    let messages =
        json!([{"role":"assistant","stopReason":"error","errorMessage":"503 Service Unavailable"}]);
    lab.omp_event("before_agent_start", json!({"prompt":"retry"}));
    lab.omp_event(
        "agent_end",
        json!({"messages":messages,"willContinue":true}),
    );
    std::thread::sleep(Duration::from_millis(2600));
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["state"], "working");
    assert!(st["failure"].is_null());
    lab.omp_event("agent_end", json!({"messages":messages}));
    let wait = lab.json(&["wait", "test/work", "--timeout", "6"]);
    assert_eq!(wait["last_event"], "StopFailure");
    assert_eq!(wait["failure"]["category"], "server");
    let path = lab.0.path().join("pens/test/work/cursor");
    let mut old: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    old["cursor"] = json!(11);
    old["last_event"] = json!("Stop");
    old["failure"] = Value::Null;
    fs::write(path, old.to_string()).unwrap();
    assert_eq!(
        lab.json(&["status", "test/work"])["failure"],
        wait["failure"]
    );
}

#[test]
fn omp_interrupt_uses_r22_behavior_and_replays_legacy_completion() {
    let lab = Lab::new();
    lab.omp_event("before_agent_start", json!({"prompt":"second"}));
    let id = lab.reminder("15");
    let message = json!({"role":"assistant","content":[],"stopReason":"aborted","errorMessage":"Interrupted by user","errorId":67112960});
    lab.omp_event("message_end", json!({"message":message}));
    lab.omp_event("agent_end", json!({"messages":[message]}));
    assert_eq!(
        lab.json(&["wait", "test/work", "--timeout", "3"])["result"],
        "interrupted"
    );
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["state"], "idle");
    assert_eq!(st["interrupted"], true);
    let out = lab.out(&["reply", "test/work"]);
    assert_eq!(out.status.code(), Some(1));
    let error: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(error["error"], "no_reply");
    assert_eq!(error["interrupted"], true);
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(lab.record(&id)["wait_done"], false);

    // A pre-R25 reader has consumed these same events as a normal completion.
    let cursor_path = lab.0.path().join("pens/test/work/cursor");
    let mut old: Value = serde_json::from_slice(&fs::read(&cursor_path).unwrap()).unwrap();
    old["cursor"] = json!(7);
    old["last_event"] = json!("Stop");
    old["interrupted"] = json!(false);
    fs::write(cursor_path, old.to_string()).unwrap();
    assert_eq!(lab.json(&["status", "test/work"])["interrupted"], true);

    lab.omp_event("before_agent_start", json!({"prompt":"continue"}));
    assert_eq!(lab.json(&["status", "test/work"])["interrupted"], false);
    let message = json!({"role":"assistant","content":[{"type":"text","text":"finished now"}],"stopReason":"stop"});
    lab.omp_event("message_end", json!({"message":message}));
    lab.omp_event("agent_end", json!({"messages":[message]}));
    assert_eq!(lab.delivered(&id)["wait_result"]["result"], "idle");
    assert_eq!(
        lab.json(&["wait", "test/work", "--timeout", "3"])["result"],
        "idle"
    );
    assert_eq!(lab.json(&["reply", "test/work"])["text"], "finished now");
}

#[test]
fn claude_transcript_interrupt_uses_r22_behavior_and_recovers() {
    let lab = Lab::new();
    lab.event("Stop", json!({"background_running":0}));
    for marker in [
        "[Request interrupted by user]",
        "[Request interrupted by user for tool use]",
    ] {
        lab.transcript_turn();
        let id = lab.reminder("15");
        lab.transcript(marker, "2024-01-01T00:00:01.000Z");
        let st = lab.json(&["status", "test/work"]);
        assert_eq!(st["state"], "idle");
        assert_eq!(st["interrupted"], true);
        // A later idle notification must not turn a detected interruption into completion.
        lab.event(
            "Notification",
            json!({"notification_type":"idle_prompt", "background_running":0}),
        );
        assert_eq!(lab.json(&["status", "test/work"])["interrupted"], true);
        assert_eq!(
            lab.json(&["wait", "test/work", "--timeout", "3"])["result"],
            "interrupted"
        );
        let out = lab.out(&["reply", "test/work"]);
        assert_eq!(out.status.code(), Some(1));
        let error: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(error["error"], "no_reply");
        assert_eq!(error["interrupted"], true);
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(lab.record(&id)["wait_done"], false);
        // Acknowledge only after the synthetic agent actually receives this input.
        let text = format!("continue {marker}");
        std::thread::scope(|scope| {
            let send = scope.spawn(|| lab.json(&["send", "test/work", &text, "--timeout", "5"]));
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let output = lab.out(&["read", "test/work"]);
                if String::from_utf8_lossy(&output.stdout).contains(&text) {
                    break;
                }
                assert!(Instant::now() < deadline, "input did not reach cat");
                std::thread::sleep(Duration::from_millis(50));
            }
            lab.event("UserPromptSubmit", json!({"prompt":text}));
            assert_eq!(send.join().unwrap()["confirmed"], true);
        });
        // The new hook can arrive before Claude writes the new user record.
        let st = lab.json(&["status", "test/work"]);
        assert_eq!(st["state"], "working");
        assert_eq!(st["interrupted"], false);
        lab.transcript("continue", "2024-01-01T00:00:02.000Z");
        lab.event("Stop", json!({"last_assistant_message":"new reply"}));
        assert_eq!(lab.json(&["status", "test/work"])["interrupted"], false);
        assert_eq!(lab.json(&["reply", "test/work"])["text"], "new reply");
        assert_eq!(lab.delivered(&id)["wait_result"]["result"], "idle");
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        for name in ["test/work", "test/controller"] {
            let _ = self.out(&["stop", name, "--timeout", "5"]);
        }
    }
}

#[test]
fn agy_interrupt_waits_for_the_next_normal_turn_and_accepts_input() {
    let lab = Lab::with_kind("agy");
    lab.event("UserPromptSubmit", json!({"prompt":"run a command"}));
    let id = lab.reminder("15");
    show_agy_screen(
        &lab,
        &format!(
            "● Bash(sleep 25)\n{AGY_INTERRUPT}\n{EDGE}\n>\n{EDGE}\n● [17:52:00] sleep 25 running\n{EDGE}"
        ),
    );
    let status = || lab.json(&["status", "test/work"]);
    let st = status();
    assert_eq!(st["state"], "idle");
    assert_eq!(st["interrupted"], true);
    assert_eq!(st["last_event"], "Interrupt");
    show_agy_screen(&lab, "Rewind conversation\n> Previous prompt");
    assert_eq!(status()["interrupted"], true);
    lab.event("PostToolUse", json!({"tool_name":"run_command"}));
    let st = status();
    assert_eq!(st["state"], "idle");
    assert_eq!(st["interrupted"], true);
    assert_eq!(
        lab.json(&["wait", "test/work", "--timeout", "3"])["result"],
        "interrupted"
    );
    assert_eq!(lab.record(&id)["wait_done"], false);

    // Acknowledge the new prompt only after it reaches the synthetic terminal.
    std::thread::scope(|scope| {
        let send = scope.spawn(|| lab.json(&["send", "test/work", "continue", "--timeout", "5"]));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !String::from_utf8_lossy(&lab.out(&["read", "test/work"]).stdout)
            .contains("continue\n")
        {
            assert!(Instant::now() < deadline, "input did not reach cat");
            std::thread::sleep(Duration::from_millis(50));
        }
        lab.event("UserPromptSubmit", json!({"prompt":"continue"}));
        assert_eq!(send.join().unwrap()["confirmed"], true);
    });
    let st = status();
    assert_eq!(st["state"], "working");
    assert_eq!(st["interrupted"], false);
    lab.event("Stop", json!({}));
    assert_eq!(lab.delivered(&id)["wait_result"]["result"], "idle");
}

const EDGE: &str = "──────────────────────────────────────────────────";
const AGY_INTERRUPT: &str = "  ⎿  Interrupted · What should Antigravity CLI do instead?";

#[test]
fn agy_interrupt_only_counts_above_the_current_input_box_in_this_turn() {
    let lab = Lab::with_kind("agy");
    let status = || lab.json(&["status", "test/work"]);
    lab.event("UserPromptSubmit", json!({"prompt":"work"}));
    let editor = format!("{EDGE}\n>\n{EDGE}\nGemini Neon (High)");
    for above in [
        "⣾ Generating...".to_owned(),
        format!("{AGY_INTERRUPT}\n⢿ Loading..."),
        format!("{AGY_INTERRUPT}\n{EDGE}\n> old prompt\n{EDGE}\n⣯ Running command... 2s"),
        format!("● {AGY_INTERRUPT}"),
        AGY_INTERRUPT.replace('⎿', ""),
        AGY_INTERRUPT.replace("instead?", "now?"),
        "  ⎿  Interrupted · What\n     should Antigravity\n     CLI do instead?".to_owned(),
    ] {
        show_agy_screen(&lab, &format!("{above}\n{editor}"));
        let st = status();
        assert_eq!(st["state"], "working", "{above}");
        assert_eq!(st["interrupted"], false, "{above}");
    }

    // Thinking, mid-reply with a draft, and running a tool at 50 columns with the / menu open.
    for screen in [
        format!("{AGY_INTERRUPT}\n{editor}"),
        format!("● Part of a reply\n{AGY_INTERRUPT}\n{EDGE}\n> draft\n{EDGE}"),
        format!(
            "● Bash(sleep 30)\n  ⎿  Interrupted · What should Antigravity CLI do\n     instead?\n{EDGE}\n> /\n{EDGE}\n  /help\n  /clear"
        ),
    ] {
        show_agy_screen(&lab, &screen);
        let st = status();
        assert_eq!(st["state"], "idle", "{screen}");
        assert_eq!(st["interrupted"], true, "{screen}");

        // The event reader sees a new prompt, but the pen's last screen predates that input.
        lab.event("UserPromptSubmit", json!({"prompt":"next"}));
        let st = status();
        assert_eq!(st["state"], "working", "{screen}");
        assert_eq!(st["interrupted"], false, "{screen}");
    }
}

// Let cat redraw the screen. Wait for the pen to see it without querying corral's turn state.
fn show_agy_screen(lab: &Lab, screen: &str) {
    use std::io::{BufRead, BufReader};
    use std::os::unix::net::UnixStream;

    let rows = screen.replace('\n', "\x1b[E");
    lab.json(&["keys", "test/work", &format!("text:\x1b[2J\x1b[H{rows}\n")]);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let mut socket = UnixStream::connect(lab.0.path().join("pens/test/work/sock")).unwrap();
        writeln!(socket, "{}", json!({"proto":1,"op":"status"})).unwrap();
        let mut line = String::new();
        BufReader::new(socket).read_line(&mut line).unwrap();
        let pen: Value = serde_json::from_str(&line).unwrap();
        if pen["screen"].as_str().unwrap().trim_end() == screen {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "screen not drawn: {}",
            pen["screen"]
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn status_records_interruption_until_new_input() {
    let lab = Lab::new();
    lab.interrupt();
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["state"], "idle");
    assert_eq!(st["interrupted"], true);
    lab.event("UserPromptSubmit", json!({"prompt":"continue"}));
    assert_eq!(lab.json(&["status", "test/work"])["interrupted"], false);
}

#[test]
fn wait_reports_interrupted_instead_of_idle() {
    let lab = Lab::new();
    lab.interrupt();
    assert_eq!(
        lab.json(&["wait", "test/work", "--timeout", "3"])["result"],
        "interrupted"
    );
}

#[test]
fn reply_does_not_return_the_previous_turn_after_interrupt() {
    let lab = Lab::new();
    lab.interrupt();
    let out = lab.out(&["reply", "test/work"]);
    assert_eq!(
        out.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let error: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(error["error"], "no_reply");
    assert_eq!(error["interrupted"], true);
}

#[test]
fn reminder_waits_through_interrupt_then_delivers_after_normal_turn() {
    let lab = Lab::new();
    lab.event("UserPromptSubmit", json!({"prompt":"second"}));
    let id = lab.reminder("10");
    lab.event("Interrupt", json!({}));
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(lab.record(&id)["wait_done"], false);
    lab.event("UserPromptSubmit", json!({"prompt":"continue"}));
    assert_eq!(lab.json(&["status", "test/work"])["interrupted"], false);
    lab.event("Stop", json!({"last_assistant_message":"finished now"}));
    assert_eq!(lab.delivered(&id)["wait_result"]["result"], "idle");
    assert_eq!(
        lab.json(&["wait", "test/work", "--timeout", "3"])["result"],
        "idle"
    );
    assert_eq!(lab.json(&["reply", "test/work"])["text"], "finished now");
}

#[test]
fn interruption_does_not_disable_reminder_timeout() {
    let lab = Lab::new();
    lab.interrupt();
    let id = lab.reminder("1.5");
    assert_eq!(lab.delivered(&id)["wait_result"]["result"], "timeout");
}

#[test]
fn normal_stop_and_stop_failure_are_not_interruptions() {
    let lab = Lab::new();
    for ev in ["Stop", "StopFailure"] {
        lab.event("UserPromptSubmit", json!({"prompt":"work"}));
        lab.event(ev, json!({"last_assistant_message":"normal reply"}));
        assert_eq!(lab.json(&["status", "test/work"])["interrupted"], false);
        assert_eq!(
            lab.json(&["wait", "test/work", "--timeout", "3"])["result"],
            "idle"
        );
        assert_eq!(lab.json(&["reply", "test/work"])["text"], "normal reply");
        let id = lab.reminder("10");
        assert_eq!(lab.delivered(&id)["wait_result"]["result"], "idle");
    }
}

#[test]
fn pi_ui_close_preserves_interruption_and_reply_protection() {
    let lab = Lab::new();
    lab.pi_event("before_agent_start", json!({"prompt":"second"}), false);
    lab.pi_event("agent_settled", json!({"aborted":true}), true);
    lab.pi_event("ui_prompt_start", json!({}), true);
    lab.pi_event("ui_prompt_end", json!({}), true);
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["state"], "idle");
    assert_eq!(st["interrupted"], true);
    assert_eq!(
        lab.json(&["wait", "test/work", "--timeout", "3"])["result"],
        "interrupted"
    );
    let out = lab.out(&["reply", "test/work"]);
    assert_eq!(out.status.code(), Some(1));
    let error: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(error["error"], "no_reply");
    assert_eq!(error["interrupted"], true);
    // Observe the closed dialog, not the legitimate blocked state while it was open.
    let id = lab.reminder("10");
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(lab.record(&id)["wait_done"], false);

    lab.pi_event("before_agent_start", json!({"prompt":"continue"}), false);
    assert_eq!(lab.json(&["status", "test/work"])["interrupted"], false);
    lab.pi_event(
        "message_end",
        json!({"message":{"role":"assistant","content":[{"type":"text","text":"finished now"}]}}),
        false,
    );
    lab.pi_event("agent_settled", json!({"aborted":false}), true);
    assert_eq!(lab.json(&["reply", "test/work"])["text"], "finished now");
    assert_eq!(lab.delivered(&id)["wait_result"]["result"], "idle");
}

#[test]
fn pi_ui_open_after_interruption_still_notifies_blocked() {
    let lab = Lab::new();
    lab.pi_event("before_agent_start", json!({"prompt":"second"}), false);
    lab.pi_event("agent_settled", json!({"aborted":true}), true);
    lab.pi_event("ui_prompt_start", json!({}), true);
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["state"], "blocked");
    assert_eq!(st["interrupted"], true);
    assert_eq!(
        lab.json(&["wait", "test/work", "--timeout", "3"])["result"],
        "blocked"
    );
    let id = lab.reminder("1.5");
    assert_eq!(lab.delivered(&id)["wait_result"]["result"], "blocked");
}

#[test]
fn claude_transcript_fallback_and_other_agents_keep_hook_behavior() {
    let lab = Lab::new();
    lab.transcript_turn();
    // No transcript, malformed transcript, and unrecognised markers do not end a turn.
    assert_eq!(lab.json(&["status", "test/work"])["state"], "working");
    fs::write(lab.0.path().join("transcript.jsonl"), "not json\n").unwrap();
    assert_eq!(lab.json(&["status", "test/work"])["state"], "working");
    lab.transcript("[Request cancelled]", "2024-01-01T00:00:01.000Z");
    assert_eq!(lab.json(&["status", "test/work"])["state"], "working");
    lab.transcript("[Request interrupted by user]", "2024-01-01T00:00:01.000Z");
    // R22's reader cached the hook without its path. R24 must replay it.
    let cursor_path = lab.0.path().join("pens/test/work/cursor");
    let mut cursor: Value = serde_json::from_slice(&fs::read(&cursor_path).unwrap()).unwrap();
    cursor["cursor"] = json!(5);
    cursor.as_object_mut().unwrap().remove("transcript_path");
    fs::write(cursor_path, cursor.to_string()).unwrap();
    assert_eq!(lab.json(&["status", "test/work"])["interrupted"], true);
    let meta_path = lab.0.path().join("pens/test/work/meta.json");
    let mut meta: Value = serde_json::from_slice(&fs::read(&meta_path).unwrap()).unwrap();
    for kind in ["codex", "pi", "omp", "amp", "agy"] {
        meta["kind"] = json!(kind);
        fs::write(&meta_path, meta.to_string()).unwrap();
        // A different agent kind starts with its own cursor, never Claude's cached state.
        fs::remove_file(lab.0.path().join("pens/test/work/cursor")).unwrap();
        let st = lab.json(&["status", "test/work"]);
        assert_eq!(st["state"], "working", "{kind}");
        assert_eq!(st["interrupted"], false, "{kind}");
    }
    meta["kind"] = json!("claude");
    fs::write(&meta_path, meta.to_string()).unwrap();
    // An actual Stop stays authoritative even when the tail still contains a marker.
    lab.event("Stop", json!({"last_assistant_message":"normal reply"}));
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["state"], "idle");
    assert_eq!(st["interrupted"], false);
    assert_eq!(lab.json(&["reply", "test/work"])["text"], "normal reply");
}

fn claude_cursor_recovery(legacy: bool) {
    let lab = Lab::new();
    lab.event("Stop", json!({"background_running":0}));
    lab.transcript_turn();
    let cursor_path = lab.0.path().join("pens/test/work/cursor");
    lab.json(&["status", "test/work"]);
    let stale = fs::read(&cursor_path).unwrap();
    lab.transcript("[Request interrupted by user]", "2024-01-01T00:00:01.000Z");
    assert_eq!(lab.json(&["status", "test/work"])["interrupted"], true);
    // Reader A's delayed write overwrites reader B's detected interruption.
    fs::write(&cursor_path, &stale).unwrap();
    lab.event("Notification", json!({"notification_type":"idle_prompt"}));
    if legacy {
        // A v5 reader replays these hooks, producing idle without interruption evidence.
        let mut old: Value = serde_json::from_slice(&stale).unwrap();
        old["cursor"] = json!(5);
        old["state"] = json!("idle");
        old["last_event"] = json!("Notification");
        old["offset"] = json!(
            fs::metadata(lab.0.path().join("pens/test/work/events"))
                .unwrap()
                .len()
        );
        old.as_object_mut().unwrap().remove("transcript_path");
        old.as_object_mut().unwrap().remove("turn_open");
        fs::write(&cursor_path, old.to_string()).unwrap();
    } else {
        // event() queries status first; restore A again so no intermediate detection survives.
        fs::write(&cursor_path, &stale).unwrap();
    }
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["state"], "idle");
    assert_eq!(st["interrupted"], true);
    assert_eq!(
        lab.json(&["wait", "test/work", "--timeout", "3"])["result"],
        "interrupted"
    );
    let reply = lab.out(&["reply", "test/work"]);
    assert_eq!(reply.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<Value>(&reply.stdout).unwrap()["interrupted"],
        true
    );
    // A real end remains authoritative even after another notification and a cache rebuild.
    for end in ["Stop", "StopFailure"] {
        if end == "StopFailure" {
            lab.event("UserPromptSubmit", json!({"prompt":"next"}));
        }
        lab.event(
            end,
            json!({"last_assistant_message":"finished", "background_running":0}),
        );
        assert_eq!(lab.json(&["status", "test/work"])["last_event"], end);
        lab.event("Notification", json!({"notification_type":"idle_prompt"}));
        fs::remove_file(&cursor_path).unwrap();
        assert_eq!(lab.json(&["status", "test/work"])["interrupted"], false);
    }
    lab.event(
        "UserPromptSubmit",
        json!({"prompt":"continue", "t":1704067202.0}),
    );
    lab.event("Notification", json!({"notification_type":"idle_prompt"}));
    fs::remove_file(&cursor_path).unwrap();
    assert_eq!(lab.json(&["status", "test/work"])["interrupted"], false);
}

#[test]
fn claude_recovers_interruption_after_stale_reader_write() {
    claude_cursor_recovery(false);
}

#[test]
fn claude_recovers_interruption_after_legacy_cursor_rebuild() {
    claude_cursor_recovery(true);
}

#[test]
fn claude_fifo_and_symlink_do_not_block_status_or_wait() {
    use std::{ffi::CString, os::unix::fs::symlink};
    let lab = Lab::new();
    lab.transcript_turn();
    let transcript = lab.0.path().join("transcript.jsonl");
    let fifo = lab.0.path().join("fifo");
    let name = CString::new(fifo.as_os_str().as_encoded_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    for linked in [false, true] {
        if linked {
            fs::rename(&transcript, &fifo).unwrap();
            symlink(&fifo, &transcript).unwrap();
        } else {
            fs::rename(&fifo, &transcript).unwrap();
        }
        for args in [
            vec!["status", "test/work"],
            vec!["wait", "test/work", "--timeout", "0.2"],
        ] {
            let mut command = Command::new(lab.0.path().join("corral"));
            command
                .args(&args)
                .env("HOME", lab.0.path())
                .env("CORRAL_HOME", lab.0.path().join("pens"))
                .env("SHELL", "/bin/sh")
                .env_remove("CODEX_SANDBOX")
                .stdout(Stdio::piped());
            let mut child = command.spawn().unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                if child.try_wait().unwrap().is_some() {
                    break;
                }
                if Instant::now() >= deadline {
                    child.kill().unwrap();
                    child.wait().unwrap();
                    panic!("{args:?} blocked on FIFO (symlink={linked})");
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let out = child.wait_with_output().unwrap();
            let value: Value = serde_json::from_slice(&out.stdout).unwrap();
            if args[0] == "status" {
                assert_eq!(value["state"], "working");
                assert_eq!(value["interrupted"], false);
            } else {
                assert_eq!(out.status.code(), Some(4), "{value}");
                assert_eq!(value["error"], "timeout");
            }
        }
    }
}

#[test]
fn claude_sidechain_with_main_session_id_is_not_an_interruption() {
    let lab = Lab::new();
    lab.transcript_turn();
    lab.transcript("[Request interrupted by user]", "2024-01-01T00:00:01.000Z");
    let path = lab.0.path().join("transcript.jsonl");
    let mut record: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    record["isSidechain"] = json!(true);
    record["agentId"] = json!("subagent");
    fs::write(path, format!("{record}\n")).unwrap();
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["state"], "working");
    assert_eq!(st["interrupted"], false);
}

fn claude_late_tool_hook(event: &str) {
    let lab = Lab::new();
    lab.transcript_turn();
    lab.transcript("[Request interrupted by user]", "2024-01-01T00:00:01.000Z");
    assert_eq!(lab.json(&["status", "test/work"])["state"], "idle");
    lab.event("StopFailure", json!({}));
    let interrupted = lab.json(&["status", "test/work"]);
    assert_eq!(interrupted["last_event"], "Interrupt");
    assert!(interrupted["failure"].is_null());
    assert_eq!(interrupted["interrupted"], true);
    let tool = json!({
        "session_id":"main", "transcript_path":lab.0.path().join("transcript.jsonl"),
        "agent_id":"background-agent", "tool_name":"Bash"
    });
    lab.hook(event, tool.clone());
    for _ in 0..2 {
        let st = lab.json(&["status", "test/work"]);
        assert_eq!(st["state"], "idle", "{event}: {st}");
        assert_eq!(st["interrupted"], true);
    }
    assert_eq!(
        lab.json(&["wait", "test/work", "--timeout", "3"])["result"],
        "interrupted"
    );
    let reply = lab.out(&["reply", "test/work"]);
    assert_eq!(reply.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<Value>(&reply.stdout).unwrap()["interrupted"],
        true
    );
    // The real send reaches cat; a synthetic hook acknowledges the new turn after receipt.
    std::thread::scope(|scope| {
        let send = scope.spawn(|| lab.json(&["send", "test/work", "continue", "--timeout", "5"]));
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if String::from_utf8_lossy(&lab.out(&["read", "test/work"]).stdout).contains("continue")
            {
                break;
            }
            assert!(Instant::now() < deadline, "input did not reach cat");
            std::thread::sleep(Duration::from_millis(50));
        }
        lab.hook(
            "UserPromptSubmit",
            json!({
                "session_id":"main", "prompt":"continue",
                "transcript_path":lab.0.path().join("transcript.jsonl")
            }),
        );
        assert_eq!(send.join().unwrap()["confirmed"], true);
    });
    // The old marker remains on disk while the new prompt hook is already visible.
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["state"], "working");
    assert_eq!(st["interrupted"], false);
    lab.hook(
        "Stop",
        json!({"session_id":"main", "last_assistant_message":"new reply"}),
    );
    assert_eq!(
        lab.json(&["wait", "test/work", "--timeout", "3"])["result"],
        "idle"
    );
    assert_eq!(lab.json(&["reply", "test/work"])["text"], "new reply");
    // Even a current marker cannot reopen a normally ended turn after another tool hook.
    for end in ["Stop", "StopFailure"] {
        // hook() queries status first. Only expose the marker once the end has arrived.
        lab.transcript("continue", "2024-01-01T00:00:00.000Z");
        lab.transcript_turn();
        assert_eq!(
            lab.json(&["status", "test/work"])["state"],
            "working",
            "{end}"
        );
        lab.hook(
            end,
            json!({"session_id":"main", "last_assistant_message":"finished"}),
        );
        lab.transcript("[Request interrupted by user]", "2024-01-01T00:00:01.000Z");
        assert_eq!(lab.json(&["status", "test/work"])["last_event"], end);
        lab.hook(event, tool.clone());
        let st = lab.json(&["status", "test/work"]);
        assert_eq!(st["state"], "working");
        assert_eq!(st["interrupted"], false);
    }
}

#[test]
fn claude_late_pre_tool_hook_preserves_interruption() {
    claude_late_tool_hook("PreToolUse");
}

#[test]
fn claude_late_post_tool_hook_preserves_interruption() {
    claude_late_tool_hook("PostToolUse");
}

fn claude_dialog_escape(tool: &str, approved: bool) {
    let lab = Lab::new();
    lab.transcript_turn();
    lab.hook("PreToolUse", json!({"session_id":"main", "tool_name":tool}));
    lab.hook(
        "PermissionRequest",
        json!({"session_id":"main", "tool_name":tool}),
    );
    lab.hook(
        "Notification",
        json!({"session_id":"main", "notification_type":"permission_prompt"}),
    );
    // Neither an open dialog nor a marker from the previous turn is an interruption.
    assert_eq!(lab.json(&["status", "test/work"])["state"], "blocked");
    for timestamp in ["2023-12-31T23:59:59.000Z", "2024-01-01T00:00:00.000Z"] {
        lab.transcript("[Request interrupted by user for tool use]", timestamp);
        let st = lab.json(&["status", "test/work"]);
        assert_eq!(st["state"], "blocked");
        assert_eq!(st["interrupted"], false);
    }
    // R42t: approval and the running command do not produce another corral hook.
    lab.transcript(
        "[Request interrupted by user for tool use]",
        "2024-01-01T00:00:01.000Z",
    );
    if approved {
        let path = lab.0.path().join("transcript.jsonl");
        let marker = fs::read_to_string(&path).unwrap();
        let result = json!({"type":"user", "sessionId":"main",
            "timestamp":"2024-01-01T00:00:00.900Z",
            "message":{"content":[{"type":"tool_result", "content":"ping stopped", "is_error":true}]},
            "toolUseResult":"User rejected tool use"});
        fs::write(path, format!("{result}\n{marker}")).unwrap();
    }
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["state"], "idle");
    assert_eq!(st["interrupted"], true);
    std::thread::scope(|scope| {
        let send = scope
            .spawn(|| lab.json(&["send", "test/work", "after-dialog-escape", "--timeout", "5"]));
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if String::from_utf8_lossy(&lab.out(&["read", "test/work"]).stdout)
                .contains("after-dialog-escape")
            {
                break;
            }
            assert!(Instant::now() < deadline, "input did not reach cat");
            std::thread::sleep(Duration::from_millis(50));
        }
        lab.hook(
            "UserPromptSubmit",
            json!({"session_id":"main", "prompt":"after-dialog-escape"}),
        );
        assert_eq!(send.join().unwrap()["confirmed"], true);
    });
}

#[test]
fn claude_permission_dialog_escape_recovers_idle() {
    claude_dialog_escape("Bash", false);
}

#[test]
fn claude_question_dialog_escape_recovers_idle() {
    claude_dialog_escape("AskUserQuestion", false);
}

#[test]
fn claude_plan_dialog_escape_recovers_idle() {
    claude_dialog_escape("ExitPlanMode", false);
}

#[test]
fn claude_approved_tool_escape_recovers_idle() {
    claude_dialog_escape("Bash", true);
}

#[test]
fn claude_command_preserves_raw_spaces_in_status_and_wait() {
    let lab = Lab::new();
    let command = "printf '中文  hello\\n'\n  ping -c 1 127.0.0.1\t";
    let body = json!({"session_id":"main", "tool_name":"Bash", "tool_input":{
        "command":command, "description":"not-recorded", "timeout":99999
    }});
    lab.hook("PreToolUse", body.clone());
    assert!(lab.json(&["status", "test/work"])["command"].is_null());
    lab.hook("PermissionRequest", body);
    lab.hook(
        "Notification",
        json!({"session_id":"main", "notification_type":"permission_prompt"}),
    );
    let expected = json!({"text":command,"truncated":false});
    assert_eq!(lab.json(&["status", "test/work"])["command"], expected);
    assert_eq!(
        lab.json(&["wait", "test/work", "--timeout", "3"])["command"],
        expected
    );
    let out = lab.out(&["wait", "test/work", "--timeout", "0"]);
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["command"],
        expected
    );
    let events = fs::read_to_string(lab.0.path().join("pens/test/work/events")).unwrap();
    assert!(
        !events.contains("not-recorded")
            && !events.contains("99999")
            && !events.contains("tool_input")
    );
}

#[test]
fn claude_command_truncates_at_a_total_json_limit() {
    let lab = Lab::new();
    let long = "中文\"\n\u{0}".repeat(8192);
    lab.hook(
        "PermissionRequest",
        json!({"session_id":"main", "tool_name":"Bash",
        "tool_input":{"command":long}}),
    );
    let command = lab.json(&["status", "test/work"])["command"].clone();
    assert_eq!(command["truncated"], true);
    assert!(serde_json::to_vec(&command).unwrap().len() <= 16 * 1024);
    let text = command["text"].as_str().unwrap();
    assert!(!text.is_empty() && long.starts_with(text) && text.len() < long.len());
}

#[test]
fn claude_command_only_belongs_to_the_current_bash_permission() {
    let lab = Lab::new();
    for (event, body) in [
        ("PermissionRequest", json!({"tool_name":"Bash"})), // old helper
        (
            "PermissionRequest",
            json!({"tool_name":"Bash", "tool_input":{"command":42}}),
        ),
        (
            "PermissionRequest",
            json!({"tool_name":"Read", "tool_input":{"command":"not-recorded"}}),
        ),
        (
            "PermissionRequest",
            json!({"tool_name":"ExitPlanMode", "tool_input":{"command":"not-recorded"}}),
        ),
        (
            "PermissionRequest",
            json!({"tool_name":"AskUserQuestion", "tool_input":{"command":"not-recorded"}}),
        ),
        (
            "PreToolUse",
            json!({"tool_name":"Bash", "tool_input":{"command":"not-recorded"}}),
        ),
        (
            "PostToolUse",
            json!({"tool_name":"Bash", "tool_input":{"command":"not-recorded"}}),
        ),
        ("UserPromptSubmit", json!({"prompt":"next"})),
        ("Stop", json!({})),
        ("SessionEnd", json!({})),
    ] {
        lab.hook(
            "PermissionRequest",
            json!({"session_id":"main", "tool_name":"Bash",
            "tool_input":{"command":"echo old"}}),
        );
        assert_eq!(
            lab.json(&["status", "test/work"])["command"]["text"],
            "echo old"
        );
        let mut body = body;
        body["session_id"] = json!("main");
        lab.hook(event, body);
        assert!(
            lab.json(&["status", "test/work"])["command"].is_null(),
            "{event}"
        );
        lab.hook(
            "Notification",
            json!({"session_id":"main", "notification_type":"permission_prompt"}),
        );
        assert!(lab.json(&["status", "test/work"])["command"].is_null());
    }
    let events = fs::read_to_string(lab.0.path().join("pens/test/work/events")).unwrap();
    assert!(!events.contains("not-recorded"));
}

#[test]
#[ignore = "set CORRAL_COMPAT_BIN to the pre-command corral binary"]
fn claude_command_new_and_old_clients_share_events() {
    let lab = Lab::new();
    for text in ["echo first", "echo second"] {
        lab.hook(
            "PermissionRequest",
            json!({"session_id":"main", "tool_name":"Bash",
            "tool_input":{"command":text}}),
        );
        // Let the old reader consume the new event before the new reader sees it.
        let out = Command::new(std::env::var_os("CORRAL_COMPAT_BIN").expect("baseline required"))
            .args(["status", "test/work"])
            .env("HOME", lab.0.path())
            .env("CORRAL_HOME", lab.0.path().join("pens"))
            .env("SHELL", "/bin/sh")
            .env_remove("CODEX_SANDBOX")
            .output()
            .unwrap();
        assert!(out.status.success());
        let old: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(old["state"], "blocked");
        assert!(old["command"].is_null());
        assert_eq!(
            lab.json(&["status", "test/work"])["command"],
            json!({"text":text,"truncated":false})
        );
    }
    lab.event("PermissionRequest", json!({"tool_name":"Bash"}));
    assert!(lab.json(&["status", "test/work"])["command"].is_null());
}

#[test]
fn claude_question_dialog_exposes_single_choice() {
    let lab = Lab::new();
    lab.transcript_turn();
    // https://code.claude.com/docs/en/hooks#pretooluse-input (AskUserQuestion).
    let body = json!({"session_id":"main", "tool_name":"AskUserQuestion", "tool_input":{
        "questions":[{"header":"颜色", "question":"本次测试选哪种颜色？",
            "options":[{"label":"红色", "description":"暖色测试"},
                       {"label":"蓝色", "description":"冷色测试"}], "multiSelect":false}],
        "answers":{"本次测试选哪种颜色？":"不应记录"}
    }});
    lab.hook("PreToolUse", body.clone());
    assert!(lab.json(&["status", "test/work"])["questions"].is_null());
    lab.hook("PermissionRequest", body);
    lab.hook(
        "Notification",
        json!({"session_id":"main", "notification_type":"permission_prompt"}),
    );
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["state"], "blocked");
    assert_eq!(
        st["questions"],
        json!({"items":[{
        "header":"颜色", "question":"本次测试选哪种颜色？", "multi_select":false,
        "options":[{"label":"红色", "description":"暖色测试"},
                   {"label":"蓝色", "description":"冷色测试"}]
    }], "truncated":false})
    );
    let events = fs::read_to_string(lab.0.path().join("pens/test/work/events")).unwrap();
    assert!(!events.contains("不应记录"));
    assert!(!events.contains("tool_input"));
    lab.transcript(
        "[Request interrupted by user for tool use]",
        "2024-01-01T00:00:01.000Z",
    );
    assert!(lab.json(&["status", "test/work"])["questions"].is_null());
}

#[test]
fn claude_questions_truncate_at_a_total_json_limit() {
    let lab = Lab::new();
    let long = "中文\"\n\u{0}".repeat(8192);
    lab.hook(
        "PermissionRequest",
        json!({"session_id":"main", "tool_name":"AskUserQuestion",
        "tool_input":{"questions":[{"header":"长题", "question":long,
            "multiSelect":true, "options":[{"label":"一", "description":"说明"}]}]}}),
    );
    let questions = lab.json(&["status", "test/work"])["questions"].clone();
    assert_eq!(questions["truncated"], true);
    assert!(serde_json::to_vec(&questions).unwrap().len() <= 16 * 1024);
    assert_eq!(questions["items"][0]["header"], "长题");
    let text = questions["items"][0]["question"].as_str().unwrap();
    assert!(!text.is_empty() && long.starts_with(text) && text.len() < long.len());
    for line in fs::read_to_string(lab.0.path().join("pens/test/work/events"))
        .unwrap()
        .lines()
    {
        let event: Value = serde_json::from_str(line).unwrap();
        if !event["questions"].is_null() {
            assert_eq!(event["questions"], questions);
        }
    }
}

fn fruit_question() -> Value {
    json!({"header":"水果", "question":"选择哪些水果？", "multiSelect":true,
        "options":[{"label":"苹果", "description":"脆口"}, {"label":"香蕉", "description":"软口"}]})
}

#[test]
fn claude_questions_preserve_multiple_choice() {
    let lab = Lab::new();
    lab.hook(
        "PermissionRequest",
        json!({"session_id":"main", "tool_name":"AskUserQuestion",
        "tool_input":{"questions":[fruit_question()]}}),
    );
    assert_eq!(
        lab.json(&["status", "test/work"])["questions"],
        json!({"items":[{
        "header":"水果", "question":"选择哪些水果？", "multi_select":true,
        "options":[{"label":"苹果", "description":"脆口"}, {"label":"香蕉", "description":"软口"}]
    }], "truncated":false})
    );
}

#[test]
fn claude_questions_preserve_all_questions_and_clear_after_the_dialog() {
    let lab = Lab::new();
    let second = json!({"header":"颜色", "question":"选哪种颜色？",
        "options":[{"label":"蓝色", "description":"冷色"}, {"label":"红色", "description":"暖色"}]});
    lab.hook(
        "PermissionRequest",
        json!({"session_id":"main", "tool_name":"AskUserQuestion",
        "tool_input":{"questions":[fruit_question(), second]}}),
    );
    assert_eq!(
        lab.json(&["status", "test/work"])["questions"],
        json!({"items":[{
        "header":"水果", "question":"选择哪些水果？", "multi_select":true,
        "options":[{"label":"苹果", "description":"脆口"}, {"label":"香蕉", "description":"软口"}]
    }, {
        "header":"颜色", "question":"选哪种颜色？", "multi_select":false,
        "options":[{"label":"蓝色", "description":"冷色"}, {"label":"红色", "description":"暖色"}]
    }], "truncated":false})
    );
    lab.hook(
        "PostToolUse",
        json!({"session_id":"main", "tool_name":"AskUserQuestion"}),
    );
    assert!(lab.json(&["status", "test/work"])["questions"].is_null());
    lab.hook(
        "Notification",
        json!({"session_id":"main", "notification_type":"permission_prompt"}),
    );
    assert!(lab.json(&["status", "test/work"])["questions"].is_null());
}

#[test]
fn claude_questions_do_not_record_other_tool_parameters() {
    let lab = Lab::new();
    for tool in ["Bash", "ExitPlanMode", "Read"] {
        lab.hook("PermissionRequest", json!({"session_id":"main", "tool_name":tool,
            "tool_input":{"questions":[fruit_question()], "command":"only-bash-command", "plan":"not-recorded"}}));
        assert!(lab.json(&["status", "test/work"])["questions"].is_null());
    }
    let events = fs::read_to_string(lab.0.path().join("pens/test/work/events")).unwrap();
    assert!(!events.contains("questions") && !events.contains("not-recorded"));
}

#[test]
#[ignore = "set CORRAL_COMPAT_BIN to the pre-R43 corral binary"]
fn claude_questions_new_and_old_clients_share_events() {
    let lab = Lab::new();
    lab.hook(
        "PermissionRequest",
        json!({"session_id":"main", "tool_name":"AskUserQuestion",
        "tool_input":{"questions":[fruit_question()]}}),
    );
    let expected = lab.json(&["status", "test/work"])["questions"].clone();
    assert!(!expected.is_null());
    for _ in 0..2 {
        let out = Command::new(std::env::var_os("CORRAL_COMPAT_BIN").expect("baseline required"))
            .args(["status", "test/work"])
            .env("HOME", lab.0.path())
            .env("CORRAL_HOME", lab.0.path().join("pens"))
            .env("SHELL", "/bin/sh")
            .env_remove("CODEX_SANDBOX")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
        let old: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(old["state"], "blocked");
        assert_eq!(old["last_tool"], "AskUserQuestion");
        assert_eq!(lab.json(&["status", "test/work"])["questions"], expected);
    }
    // An older hook's next dialog has no questions; do not reuse the previous dialog's text.
    lab.event("PermissionRequest", json!({"tool_name":"AskUserQuestion"}));
    let st = lab.json(&["status", "test/work"]);
    assert_eq!(st["state"], "blocked");
    assert!(st["questions"].is_null());
}
