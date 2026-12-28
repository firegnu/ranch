use super::{Lab, detail, error, page};
use serde_json::{Value, json};
use std::{fs, io::Write};

fn file(lab: &Lab, session: &str) -> fs::File {
    let dir = lab
        .root
        .path()
        .join(".gemini/antigravity-cli/brain")
        .join(session)
        .join(".system_generated/logs");
    fs::create_dir_all(&dir).unwrap();
    fs::File::create(dir.join("transcript_full.jsonl")).unwrap()
}

// The global hook reports has_transcript without a transcript_path.
fn start(lab: &Lab, session: &str) {
    let instance = &lab.json(&["status", "lab/main"])["instance"];
    let row = json!({"v":1,"inst":instance,"ev":"SessionStart","t":123.0,
        "session_id":session,"cwd":"/tmp","has_transcript":true});
    let mut events = fs::OpenOptions::new()
        .append(true)
        .open(lab.root.path().join("pens/lab/main/events"))
        .unwrap();
    writeln!(events, "{row}").unwrap();
}

fn session() -> (Lab, fs::File) {
    let lab = Lab::new();
    lab.recognized_as("agy");
    start(&lab, "s");
    lab.event("UserPromptSubmit", json!({"session_id":"s","prompt":"go"}));
    let f = file(&lab, "s");
    (lab, f)
}

fn step(index: u64, kind: &str, mut row: Value) -> Value {
    row["step_index"] = json!(index);
    row["type"] = json!(kind);
    row["created_at"] = json!("2024-01-01T00:00:01Z");
    row
}

fn user(index: u64, text: &str) -> Value {
    step(
        index,
        "USER_INPUT",
        json!({"content":format!(
        "<USER_REQUEST>\n{text}\n</USER_REQUEST>\n<ADDITIONAL_METADATA>hidden</ADDITIONAL_METADATA>")}),
    )
}

fn calls(index: u64, tools: Value) -> Value {
    step(index, "PLANNER_RESPONSE", json!({"tool_calls":tools}))
}

fn result(index: u64, status: &str, text: &str) -> Value {
    step(
        index,
        "GENERIC",
        json!({"status":status,"content":format!(
        "Created At: 2024-01-01T08:00:01+08:00\nCompleted At: 2024-01-01T08:00:03+08:00\n{text}")}),
    )
}

fn finished(index: u64, task: u64, message: &str) -> Value {
    step(
        index,
        "SYSTEM_MESSAGE",
        json!({"content":format!(
        "Notice: Task id \"s/task-{task}\" {message}")}),
    )
}

fn append(f: &mut fs::File, rows: &[Value]) {
    for row in rows {
        writeln!(f, "{row}").unwrap();
    }
}

fn after(lab: &Lab, p: &Value) -> Value {
    page(lab, &["--after", p["after"].as_str().unwrap()])
}

fn before(lab: &Lab, p: &Value) -> Value {
    page(
        lab,
        &["--before", p["before"].as_str().unwrap(), "--limit", "1"],
    )
}

#[test]
fn current_model_includes_effort_in_its_name() {
    let (lab, mut f) = session();
    let reply = |index, model: &str| {
        step(
            index,
            "PLANNER_RESPONSE",
            json!({"model":model,"content":"ok"}),
        )
    };
    append(&mut f, &[reply(1, "first-low")]);
    let first = page(&lab, &[]);
    append(&mut f, &[reply(2, "second-high")]);
    let changed = after(&lab, &first);
    assert_eq!(changed["model"], "second-high");
    assert_eq!(changed.get("effort"), Some(&Value::Null));
}

#[test]
fn empty_missing_and_switched_sessions() {
    let lab = Lab::new();
    lab.recognized_as("agy");
    assert_eq!(
        lab.json(&["status", "lab/main"])["supports"],
        json!({"transcript":true,"steer":false,"answer":false})
    );
    assert_eq!(page(&lab, &[])["items"], json!([]));
    start(&lab, "s");
    assert_eq!(page(&lab, &[])["items"], json!([]));
    lab.event("UserPromptSubmit", json!({"session_id":"s","prompt":"go"}));
    lab.event("Stop", json!({"session_id":"s"}));
    error(&lab, &[], 1, "transcript_unreadable");
    append(&mut file(&lab, "s"), &[user(0, "old")]);
    let p = page(&lab, &[]);
    start(&lab, "next");
    append(&mut file(&lab, "next"), &[user(0, "new")]);
    let next = after(&lab, &p);
    assert_eq!(next["reset"], true);
    assert_eq!(next["session"], "next");
    assert_eq!(next["items"][0]["text"], "new");
}

#[test]
fn user_body_and_incomplete_lines() {
    let (lab, mut f) = session();
    let text = "\n  /demo <tag>\n\n</USER_REQUEST>\n  end  \n";
    append(
        &mut f,
        &[
            user(0, text),
            step(1, "SYSTEM_MESSAGE", json!({"content":"hidden"})),
            step(2, "FUTURE", json!({})),
        ],
    );
    write!(f, "broken\n{}", user(3, "more")).unwrap();
    let p = page(&lab, &[]);
    assert_eq!(p["items"].as_array().unwrap().len(), 2);
    assert_eq!(p["items"][0]["kind"], "user");
    assert_eq!(p["items"][0]["text"], text);
    assert_eq!(p["items"][0]["at"], 1704067201.0);
    assert_eq!(p["items"][1]["kind"], "other");
    writeln!(f).unwrap();
    let delta = after(&lab, &p);
    assert_eq!(delta["items"].as_array().unwrap().len(), 1);
    assert_eq!(delta["items"][0]["text"], "more");
}

#[test]
fn parallel_calls_update_by_step() {
    let (lab, mut f) = session();
    let mut plan = calls(
        1,
        json!([
            {"name":"run_command","args":{"CommandLine":"check"}},
            {"name":"read_file","args":{"Path":"x"}},
            {"name":"update_steps","args":{}}
        ]),
    );
    plan["thinking"] = json!("hidden");
    plan["content"] = json!("hello");
    append(&mut f, &[user(0, "go"), plan]);
    let p = page(&lab, &[]);
    let items = &p["items"];
    assert_eq!(items[1]["kind"], "thinking");
    assert!(items[1]["seconds"].is_null());
    assert!(!p.to_string().contains("hidden"));
    assert_eq!(items[2]["text"], "hello");
    for (i, action) in ["run", "read", "other"].iter().enumerate() {
        assert_eq!(items[i + 3]["action"], *action);
        assert_eq!(items[i + 3]["status"], "running");
    }
    assert_eq!(items[3]["target"], "check");
    assert_eq!(items[4]["target"], "x");
    let mut run = result(2, "DONE", "bad");
    run["exit_code"] = json!(1);
    append(&mut f, &[run, result(3, "DONE", "body")]);
    let delta = page(
        &lab,
        &["--after", p["after"].as_str().unwrap(), "--limit", "1"],
    );
    assert_eq!(delta["more"], true);
    let done = &delta["items"][0];
    assert_eq!(done["id"], items[3]["id"]);
    assert_eq!(done["status"], "failed");
    assert_eq!(done["seconds"], 2.0);
    let rest = after(&lab, &delta);
    assert_eq!(rest["items"].as_array().unwrap().len(), 1);
    assert_eq!(rest["items"][0]["id"], items[4]["id"]);
    assert_eq!(rest["items"][0]["status"], "ok");
    assert!(
        detail(&lab, &rest["items"][0])["output"]["text"]
            .as_str()
            .unwrap()
            .ends_with("body")
    );
}

#[test]
fn background_completion_cancellation_and_missing_result() {
    let (lab, mut f) = session();
    let run = json!({"name":"run_command","args":{"CommandLine":"check"}});
    append(
        &mut f,
        &[
            user(0, "go"),
            calls(1, json!([run, run, run])),
            result(2, "RUNNING", "pending"),
            result(3, "RUNNING", "pending"),
            result(4, "RUNNING", "pending"),
        ],
    );
    let p = page(&lab, &[]);
    for i in 1..=3 {
        assert_eq!(p["items"][i]["status"], "running");
        assert!(p["items"][i]["seconds"].is_null());
    }
    append(
        &mut f,
        &[
            finished(
                5,
                2,
                "finished with result:\nDuration: 9m9s\nCommand exited with code 0.\nanswer",
            ),
            finished(6, 3, "was canceled with result:\nstopped"),
        ],
    );
    let delta = after(&lab, &p);
    let done = &delta["items"];
    assert_eq!(done.as_array().unwrap().len(), 2);
    assert_eq!(done[0]["id"], p["items"][1]["id"]);
    assert_eq!(done[0]["status"], "ok");
    assert_eq!(done[0]["seconds"], 549.0);
    assert!(
        detail(&lab, &done[0])["output"]["text"]
            .as_str()
            .unwrap()
            .ends_with("answer")
    );
    assert_eq!(done[1]["id"], p["items"][2]["id"]);
    assert_eq!(done[1]["status"], "failed");
    lab.event("Stop", json!({"session_id":"s"}));
    let closed = after(&lab, &delta);
    assert_eq!(closed["items"].as_array().unwrap().len(), 1);
    assert_eq!(closed["items"][0]["id"], p["items"][3]["id"]);
    assert_eq!(closed["items"][0]["status"], "unknown");
    assert_eq!(after(&lab, &closed)["items"], json!([]));
}

#[test]
fn edits_use_reported_counts_and_only_applied_fragments() {
    let (lab, mut f) = session();
    let single = json!({"name":"edit_file","args":{"Path":"a","Target":"old","Replacement":"new"}});
    let multi = json!({"name":"edit_file","args":{"Path":"b","Edits":[
        {"Target":"x","Replacement":"y"},{"Target":"more","Replacement":""}]}});
    let write = json!({"name":"write_file","args":{"Path":"c","Content":"full","Overwrite":true}});
    append(
        &mut f,
        &[
            calls(0, json!([single, multi, write, single, write])),
            result(1, "DONE", "Updated (+2/-1 lines)"),
            result(2, "DONE", "Updated (+1/-2 lines)"),
            result(3, "DONE", "Created file."),
            result(4, "ERROR", "missing"),
            result(5, "ERROR", "denied"),
        ],
    );
    let items = &page(&lab, &[])["items"];
    assert_eq!(items[0]["action"], "edit");
    assert_eq!(items[0]["target"], "a");
    assert_eq!(items[0]["added"], 2);
    assert_eq!(items[0]["removed"], 1);
    let change = &detail(&lab, &items[0])["changes"][0];
    assert_eq!(change["old"]["text"], "old");
    assert_eq!(change["new"]["text"], "new");
    assert_eq!(items[1]["removed"], 2);
    let changes = &detail(&lab, &items[1])["changes"];
    assert_eq!(changes.as_array().unwrap().len(), 2);
    assert_eq!(changes[0]["file"], "b");
    assert_eq!(changes[0]["new"]["text"], "y");
    assert_eq!(changes[1]["old"]["text"], "more");
    assert_eq!(changes[1]["new"]["text"], "");
    assert!(items[2]["added"].is_null() && items[2]["removed"].is_null());
    let change = &detail(&lab, &items[2])["changes"][0];
    assert!(change["old"].is_null());
    assert_eq!(change["new"]["text"], "full");
    for i in [3, 4] {
        assert_eq!(items[i]["status"], "failed");
        assert!(items[i]["added"].is_null() && items[i]["removed"].is_null());
        assert!(detail(&lab, &items[i])["changes"].is_null());
    }
}

#[test]
fn consecutive_rewinds_keep_only_current_results_and_page_to_root() {
    let (lab, mut f) = session();
    let run = json!({"name":"run_command","args":{"CommandLine":"check"}});
    append(
        &mut f,
        &[
            user(0, "root"),
            calls(1, json!([run])),
            result(2, "RUNNING", "pending"),
            user(3, "old"),
            finished(4, 2, "finished with result:\nCommand exited with code 0."),
        ],
    );
    let original = page(&lab, &["--limit", "1"]);
    append(
        &mut f,
        &[
            user(3, "middle"),
            calls(4, json!([run])),
            result(5, "ERROR", "old"),
        ],
    );
    let middle = after(&lab, &original);
    assert_eq!(middle["reset"], true);
    assert_eq!(middle["items"][1]["status"], "unknown");
    assert_eq!(middle["items"][3]["status"], "failed");
    append(
        &mut f,
        &[
            user(3, "new"),
            calls(4, json!([run])),
            result(5, "DONE", "current"),
            finished(
                6,
                2,
                "finished with result:\nDuration: 9s\nCommand exited with code 2.",
            ),
        ],
    );
    let p = after(&lab, &middle);
    assert_eq!(p["reset"], true);
    let items = &p["items"];
    assert_eq!(items.as_array().unwrap().len(), 4);
    assert_eq!(items[0]["text"], "root");
    assert_eq!(items[1]["seconds"], 9.0);
    assert_eq!(items[1]["status"], "failed");
    assert_eq!(items[2]["text"], "new");
    assert_eq!(items[3]["status"], "ok");
    let mut one = before(&lab, &original);
    for i in (0..4).rev() {
        assert_eq!(one["reset"], i == 3);
        assert_eq!(one["items"], json!([items[i]]));
        if i > 0 {
            one = before(&lab, &one);
        }
    }
    assert!(one["before"].is_null());
    error(
        &lab,
        &["--item", middle["items"][3]["id"].as_str().unwrap()],
        1,
        "item_not_found",
    );
    assert_eq!(after(&lab, &p)["items"], json!([]));
}

#[test]
fn interruptions_compaction_and_only_unrecovered_errors() {
    let (lab, mut f) = session();
    let run = json!({"name":"run_command","args":{"CommandLine":"check"}});
    append(
        &mut f,
        &[
            user(0, "go"),
            calls(1, json!([run, run])),
            result(2, "CANCELED", "stop"),
        ],
    );
    let first = page(&lab, &[]);
    assert_eq!(first["items"][3]["event"], "interrupted");
    append(
        &mut f,
        &[
            result(3, "CANCELED", "stop"),
            user(4, "again"),
            step(
                5,
                "PLANNER_RESPONSE",
                json!({"status":"CANCELED","content":"partial"}),
            ),
            user(6, "retry"),
            step(7, "ERROR_MESSAGE", json!({"error":"temporary"})),
            step(8, "PLANNER_RESPONSE", json!({"content":"ok"})),
            step(9, "CHECKPOINT", json!({})),
            user(10, "last"),
            step(11, "ERROR_MESSAGE", json!({"error":"first"})),
            step(12, "ERROR_MESSAGE", json!({"error":"final"})),
        ],
    );
    let p = page(&lab, &[]);
    let items = &p["items"];
    assert_eq!(items.as_array().unwrap().len(), 11);
    assert_eq!(items[1]["status"], "failed");
    assert_eq!(items[2]["status"], "failed");
    assert_eq!(items[3], first["items"][3]);
    assert_eq!(items[5]["text"], "partial");
    assert_eq!(items[6]["event"], "interrupted");
    assert_eq!(items[8]["text"], "ok");
    assert_eq!(items[9]["event"], "compacted");
    lab.event("StopFailure", json!({"session_id":"s"}));
    let delta = after(&lab, &p);
    assert_eq!(delta["items"].as_array().unwrap().len(), 1);
    assert_eq!(delta["items"][0]["event"], "error");
    assert_eq!(delta["items"][0]["text"], "final");
    assert_eq!(after(&lab, &delta)["items"], json!([]));
}
