use super::{Lab, hold_stop_test_lock};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, Write},
    os::unix::{fs::PermissionsExt, net::UnixListener},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
}

fn read(path: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn fixture(dir: &Path, started: f64, instance: &str, events: &[(f64, &str)]) -> fs::File {
    fs::create_dir_all(dir).unwrap();
    let lock = hold_stop_test_lock(&dir.join("lock"));
    fs::write(
        dir.join("meta.json"),
        json!({
            "proto":1,"instance":instance,"kind":"claude","cwd":"/tmp","started":started,
            "started_by":{"name":"lab/parent","instance":"parent"},"argv":["private-argv"]
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        dir.join("labels.json"),
        json!({"instance":instance,"labels":{"task":"test"}}).to_string(),
    )
    .unwrap();
    let mut file = fs::File::create(dir.join("events")).unwrap();
    for (t, ev) in events {
        writeln!(
            file,
            "{}",
            json!({
                "v":1,"inst":instance,"session_id":"main","cwd":"/tmp","has_transcript":true,
                "t":t,"ev":ev,"prompt":"private-prompt","last_assistant_message":"private-reply",
                "questions":["private-question"],"command":"private-command","title":"private-title"
            })
        )
        .unwrap();
    }
    lock
}

#[test]
fn segments_since_replay_and_archive_only_the_public_fields() {
    let lab = Lab::new();
    let root = lab.root.path().join("pens");
    let dir = root.join("lab/main");
    let t = now().floor() - 60.0;
    let lock = fixture(
        &dir,
        t,
        "abc123",
        &[
            (t + 1.0, "SessionStart"),
            (t + 2.0, "UserPromptSubmit"),
            (t + 3.0, "PreToolUse"),
            (t + 4.0, "PermissionRequest"),
            (t + 5.0, "PostToolUse"),
            (t + 6.0, "StopFailure"),
            (t + 7.0, "UserPromptSubmit"),
            (t + 8.0, "Interrupt"),
            (t + 9.0, "UserPromptSubmit"),
            (t + 10.0, "Stop"),
            (t + 11.0, "SessionEnd"),
        ],
    );
    let mut expected = json!({
        "name":"lab/main","instance":"abc123","kind":"claude","cwd":"/tmp","started":t,
        "labels":{"task":"test"},"started_by":{"name":"lab/parent","instance":"parent"},
        "ended":null,"ended_estimated":false,"segments":[
            {"state":"starting","start":t,"end":t+1.0,"event":null},
            {"state":"idle","start":t+1.0,"end":t+2.0,"event":"SessionStart"},
            {"state":"working","start":t+2.0,"end":t+4.0,"event":"UserPromptSubmit"},
            {"state":"blocked","start":t+4.0,"end":t+5.0,"event":"PermissionRequest"},
            {"state":"working","start":t+5.0,"end":t+6.0,"event":"PostToolUse"},
            {"state":"idle","start":t+6.0,"end":t+7.0,"event":"StopFailure"},
            {"state":"working","start":t+7.0,"end":t+8.0,"event":"UserPromptSubmit"},
            {"state":"idle","start":t+8.0,"end":t+9.0,"event":"Interrupt"},
            {"state":"working","start":t+9.0,"end":t+10.0,"event":"UserPromptSubmit"},
            {"state":"idle","start":t+10.0,"end":t+11.0,"event":"Stop"},
            {"state":"exiting","start":t+11.0,"end":null,"event":"SessionEnd"}
        ]
    });
    let all = lab.json(&["history"]);
    assert_eq!(all["ok"], true);
    assert_eq!(all["oldest"], all["now"].as_f64().unwrap() - 86400.0);
    assert_eq!(all["agents"], json!([expected]));
    assert!(!all.to_string().contains("private-"));
    let mut old = read(dir.join("cursor"));
    assert_eq!(old["cursor"], 11);
    old["cursor"] = json!(10);
    old["segments"] = json!([[null, "starting", null]]);
    fs::write(dir.join("cursor"), old.to_string()).unwrap();
    assert_eq!(
        lab.json(&["history", "--since", "0"])["agents"],
        all["agents"]
    );
    assert_eq!(read(dir.join("cursor"))["cursor"], 11);
    let since = |at: f64| lab.json(&["history", "--since", &at.to_string()])["agents"].clone();
    for (at, first) in [(t + 3.5, 2), (t + 4.0, 3)] {
        assert_eq!(
            since(at)[0]["segments"].as_array().unwrap().as_slice(),
            &expected["segments"].as_array().unwrap()[first..]
        );
    }
    assert_eq!(since(now() + 60.0), json!([]));
    let end = t + 13.0;
    fs::write(
        dir.join("exit.json"),
        json!({"instance":"abc123","t":end}).to_string(),
    )
    .unwrap();
    drop(lock);
    assert_eq!(lab.json(&["ls"])["agents"], json!([]));
    assert!(!dir.exists());
    expected["ended"] = json!(end);
    expected["segments"][10]["end"] = json!(end);
    let archive = root.join(".history/abc123.json");
    assert_eq!(read(&archive), expected);
    assert_eq!(
        fs::metadata(&archive).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        since(end - 0.1)[0]["segments"],
        json!([expected["segments"][10]])
    );
    assert_eq!(since(end), json!([]));
    assert_eq!(lab.json(&["history"])["agents"], json!([expected]));
}

#[test]
fn expires_by_end_and_estimates_missing_exits() {
    let lab = Lab::new();
    let root = lab.root.path().join("pens");
    let dir = root.join("lab/main");
    let old = now().floor() - 2.0 * 86400.0;
    let lock = fixture(
        &dir,
        old,
        "abc123",
        &[
            (old + 1.0, "SessionStart"),
            (old + 2.0, "UserPromptSubmit"),
            (old + 3.0, "Stop"),
        ],
    );
    assert_eq!(
        lab.json(&["history"])["agents"][0]["segments"],
        json!([
            {"state":"idle","start":old+3.0,"end":null,"event":"Stop"}
        ])
    );
    assert_eq!(
        read(dir.join("cursor"))["segments"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    drop(lock);
    let t = now().floor() - 100.0;
    drop(fixture(
        &root.join("lost"),
        t,
        "abc124",
        &[
            (t + 1.0, "SessionStart"),
            (t + 2.0, "PreToolUse"),
            (t + 3.0, "PostToolUse"),
        ],
    ));
    drop(fixture(&root.join("empty"), t, "abc125", &[]));
    assert_eq!(lab.json(&["ls"])["agents"], json!([]));
    let history = lab.json(&["history"]);
    let runs = history["agents"].as_array().unwrap();
    assert_eq!(runs.len(), 2);
    for (id, end) in [("abc124", t + 3.0), ("abc125", t)] {
        let run = runs.iter().find(|a| a["instance"] == id).unwrap();
        assert_eq!(run["ended_estimated"], true);
        assert_eq!(run["ended"], end);
        assert_eq!(
            run["segments"].as_array().unwrap().last().unwrap()["end"],
            end
        );
    }
    for (id, op) in [("abc124", "ls"), ("abc125", "history")] {
        let path = root.join(format!(".history/{id}.json"));
        let mut archive = read(&path);
        archive["ended"] = json!(old);
        fs::write(&path, archive.to_string()).unwrap();
        if op == "ls" {
            drop(fixture(&dir, t, "abc126", &[]));
        }
        lab.json(&[op]);
        assert!(!path.exists());
    }
}

#[test]
fn same_name_restart_and_unwritable_archive() {
    for writable in [true, false] {
        let lab = Lab::new();
        let root = lab.root.path().join("pens");
        let dir = root.join("lab/main");
        let start = || lab.json(&["start", "lab/main", "--", "/bin/cat"]);
        let first = start();
        if !writable {
            fs::write(root.join(".history"), "not a directory").unwrap();
        }
        assert_eq!(lab.json(&["stop", "lab/main"])["stopped_by"], "SIGHUP");
        let ended = read(dir.join("exit.json"))["t"].clone();
        let second = start();
        let history = lab.json(&["history"]);
        let runs = history["agents"].as_array().unwrap();
        assert_eq!(runs.len(), if writable { 2 } else { 1 });
        for run in runs {
            assert_eq!(run["name"], "lab/main");
            let end = if run["instance"] == first["instance"] {
                &ended
            } else {
                &Value::Null
            };
            assert_eq!(run["ended"], *end);
            assert_eq!(run["ended_estimated"], false);
            assert_eq!(
                run["segments"],
                json!([{"state":"unknown","start":run["started"],"end":end,"event":null}])
            );
        }
        assert_eq!(
            runs.iter()
                .filter(|a| a["instance"] == second["instance"])
                .count(),
            1
        );
        assert_eq!(lab.json(&["stop", "lab/main"])["stopped_by"], "SIGHUP");
        assert_eq!(lab.json(&["ls"])["agents"], json!([]));
        assert!(!dir.exists());
    }
}

#[test]
fn upgrade_preserves_segments_once() {
    let lab = Lab::new();
    lab.recognized();
    lab.event(
        "SessionStart",
        json!({"session_id":"main","cwd":"/tmp","transcript_path":lab.root.path().join("transcript")}),
    );
    lab.event(
        "UserPromptSubmit",
        json!({"session_id":"main","prompt":"private-prompt"}),
    );
    let before = lab.json(&["history"])["agents"].clone();
    assert_eq!(before[0]["segments"][2]["state"], "working");
    let new = lab.root.path().join("new");
    super::common::copy_exe(&lab.core, &new);
    assert_eq!(
        lab.json(&["upgrade", "lab/main", "--exe", new.to_str().unwrap()])["result"],
        "complete"
    );
    assert_eq!(lab.json(&["history"])["agents"], before);
    lab.event(
        "Stop",
        json!({"session_id":"main","last_assistant_message":"private-reply"}),
    );
    let after = lab.json(&["history"]);
    assert_eq!(after["agents"].as_array().unwrap().len(), 1);
    let run = &after["agents"][0];
    assert_eq!(run["instance"], before[0]["instance"]);
    assert_eq!(run["segments"].as_array().unwrap().len(), 4);
    assert_eq!(run["segments"][3]["event"], "Stop");
    assert!(!after.to_string().contains("private-"));
}

#[test]
fn stop_keeps_exit_record_while_ls_and_history_read_the_stopped_run() {
    pending_stop(false);
}

#[test]
fn restart_before_stop_returns_keeps_both_runs_in_history() {
    pending_stop(true);
}

fn pending_stop(restart: bool) {
    let lab = Lab::new();
    let dir = lab.root.path().join("pens/lab/main");
    let t = now().floor() - 10.0;
    let lock = fixture(&dir, t, "abc123", &[(t + 1.0, "SessionStart")]);
    let listener = UnixListener::bind(dir.join("sock")).unwrap();
    let stop = lab
        .cmd()
        .args([
            "stop",
            "lab/main",
            "--timeout",
            if restart { "0.05" } else { "3" },
        ])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let accept = |op: &str| {
        let (socket, _) = listener.accept().unwrap();
        let mut line = String::new();
        std::io::BufReader::new(&socket)
            .read_line(&mut line)
            .unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["op"], op);
        socket
    };
    let ack = r#"{"proto":1,"ok":true,"instance":"abc123"}"#;
    writeln!(accept("status"), "{ack}").unwrap();
    let mut request = accept("stop");
    // Keep the caller holding stop.lock until after listing and the optional restart.
    fs::write(
        dir.join("exit.json"),
        json!({
            "instance":"abc123","t":t+5.0,"code":0,"stop_step":"SIGHUP"
        })
        .to_string(),
    )
    .unwrap();
    drop(listener);
    fs::remove_file(dir.join("sock")).unwrap();
    drop(lock);
    let (ls, pending, start) = std::thread::scope(|scope| {
        let listing = scope.spawn(|| lab.out(&["ls"]));
        let pending = scope.spawn(|| lab.out(&["history"]));
        let start = restart.then(|| lab.out(&["start", "lab/main", "--", "/bin/cat"]));
        (listing.join().unwrap(), pending.join().unwrap(), start)
    });
    writeln!(request, "{ack}").unwrap();
    drop(request);
    let stopped = stop.wait_with_output().unwrap();
    if let Some(start) = start {
        assert!(
            start.status.success(),
            "{}",
            String::from_utf8_lossy(&start.stdout)
        );
        let new: Value = serde_json::from_slice(&start.stdout).unwrap();
        let history = lab.json(&["history"]);
        let runs = history["agents"].as_array().unwrap();
        assert_eq!(runs.len(), 2);
        assert!(
            runs.iter()
                .any(|a| a["instance"] == new["instance"] && a["ended"].is_null())
        );
    } else {
        assert!(ls.status.success());
        assert_eq!(
            serde_json::from_slice::<Value>(&ls.stdout).unwrap()["agents"],
            json!([])
        );
        assert!(stopped.status.success());
        assert_eq!(
            serde_json::from_slice::<Value>(&stopped.stdout).unwrap(),
            json!({
                "ok":true,"name":"lab/main","instance":"abc123","exit_code":0,"stopped_by":"SIGHUP"
            })
        );
    }
    for out in [pending, lab.out(&["history"])] {
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
        let history: Value = serde_json::from_slice(&out.stdout).unwrap();
        let old: Vec<_> = history["agents"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| a["instance"] == "abc123")
            .collect();
        assert_eq!(old.len(), 1);
        assert_eq!(old[0]["ended"], t + 5.0);
        assert_eq!(
            old[0]["segments"],
            json!([
                {"state":"starting","start":t,"end":t+1.0,"event":null},
                {"state":"idle","start":t+1.0,"end":t+5.0,"event":"SessionStart"}
            ])
        );
    }
}

#[test]
#[ignore = "R61 one-shot timing comparison, run explicitly in release mode"]
fn warm_history_cost() {
    use std::time::Instant;

    let lab = Lab::new();
    let program = lab.root.path().join("claude");
    fs::write(&program, "#!/bin/sh\nexec /bin/cat\n").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    struct Pens<'a>(&'a Lab, Vec<String>);
    impl Drop for Pens<'_> {
        fn drop(&mut self) {
            for name in &self.1 {
                let _ = self.0.out(&["stop", name]);
            }
        }
    }
    let mut pens = Pens(&lab, Vec::new());
    for i in 0..20 {
        pens.1.push(format!("bench/a{i}"));
        let name = pens.1.last().unwrap();
        let start = lab.json(&[
            "start",
            name,
            "--cwd",
            "/tmp",
            "--",
            program.to_str().unwrap(),
        ]);
        let dir = lab.root.path().join("pens").join(name);
        let events = dir.join("events");
        let mut file = std::io::BufWriter::new(fs::File::create(&events).unwrap());
        let t = now();
        for i in 0..5000 {
            let ev = match i {
                0 => "SessionStart",
                i if i % 2 == 1 => "PreToolUse",
                _ => "PermissionRequest",
            };
            writeln!(
                file,
                "{}",
                json!({
                    "v":1,"inst":start["instance"],"session_id":"main","has_transcript":true,
                    "cwd":"/tmp","t":t + f64::from(i)*0.000001,"ev":ev
                })
            )
            .unwrap();
        }
        file.flush().unwrap();
        lab.json(&["status", name]);
        let cursor = read(dir.join("cursor"));
        assert_eq!(cursor["offset"], fs::metadata(&events).unwrap().len());
        assert_eq!(cursor["segments"].as_array().unwrap().len(), 1000);
    }
    let measure = |op: &str| {
        let begin = Instant::now();
        let out = lab.out(&[op]);
        let elapsed = begin.elapsed();
        eprintln!("{op}: {elapsed:?} ({} bytes)", out.stdout.len());
        (elapsed, out)
    };
    let (ls_time, ls) = measure("ls");
    let (history_time, history) = measure("history");
    drop(pens);
    for out in [ls, history] {
        assert!(out.status.success());
        let value: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(value["agents"].as_array().unwrap().len(), 20);
    }
    assert!(history_time <= ls_time + std::time::Duration::from_millis(50));
}
