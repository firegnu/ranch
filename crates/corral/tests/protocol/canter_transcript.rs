use super::{Lab, detail, error, page};
use serde_json::{Value, json};
use std::{fs, io::Write};

fn publish(lab: &Lab, id: &str, path: Option<&std::path::Path>) {
    let mut session = json!({"sessionId":id});
    if let Some(path) = path {
        session["transcriptPath"] = json!(path);
    }
    fs::write(
        lab.root.path().join("pens/lab/main/canter-session.json"),
        session.to_string(),
    )
    .unwrap();
}

fn start(lab: &Lab, id: &str) {
    let instance = &lab.json(&["status", "lab/main"])["instance"];
    let mut events = fs::OpenOptions::new()
        .append(true)
        .open(lab.root.path().join("pens/lab/main/events"))
        .unwrap();
    writeln!(
        events,
        "{}",
        json!({"v":1,"inst":instance,"ev":"SessionStart","t":123.0,
        "session_id":id,"cwd":"/tmp","has_transcript":true})
    )
    .unwrap();
}

fn session() -> (Lab, fs::File) {
    let lab = Lab::new();
    lab.recognized_as("canter");
    let path = lab.root.path().join("events.jsonl");
    let file = fs::File::create(&path).unwrap();
    publish(&lab, "s", Some(&path));
    start(&lab, "s");
    (lab, file)
}

fn event(seq: u64, kind: &str, mut row: Value) -> Value {
    row["sessionId"] = json!("s");
    row["seq"] = json!(seq);
    row["timestamp"] = json!(seq * 500);
    row["type"] = json!(kind);
    row
}

fn begin(seq: u64, id: &str) -> Value {
    event(seq, "turn.started", json!({"turn":{"id":id}}))
}

fn end(seq: u64, id: &str) -> Value {
    event(
        seq,
        "turn.completed",
        json!({"turn":{"id":id,"status":"completed"}}),
    )
}

fn done(seq: u64, turn: &str, item: Value) -> Value {
    event(seq, "item.completed", json!({"turnId":turn,"item":item}))
}

fn started(seq: u64, item: Value) -> Value {
    event(seq, "item.started", json!({"turnId":"t","item":item}))
}

fn message(seq: u64, turn: &str, text: &str) -> Value {
    done(
        seq,
        turn,
        json!({"type":"agentMessage","id":format!("a{seq}"),"text":text}),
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

#[test]
fn current_model_changes_without_new_items() {
    let (lab, mut f) = session();
    let settings = |seq, model: &str| {
        event(
            seq,
            "session.updated",
            json!({"settings":{"model":model,"reasoningEffort":"high"}}),
        )
    };
    append(&mut f, &[settings(1, "first")]);
    let initial = page(&lab, &[]);
    assert_eq!(initial["model"], "first");
    assert_eq!(initial["effort"], "high");
    append(&mut f, &[settings(2, "second")]);
    let changed = after(&lab, &initial);
    assert_eq!(changed["model"], "second");
    assert_eq!(changed["effort"], "high");
    assert_eq!(changed["items"], json!([]));
    assert_eq!(changed["reset"], false);
    assert_eq!(changed["more"], false);
}

#[test]
fn empty_legacy_mismatched_and_new_session() {
    let (lab, _file) = session();
    assert_eq!(
        lab.json(&["status", "lab/main"])["supports"],
        json!({"transcript":true,"answer":true,"steer":true})
    );
    let p = page(&lab, &[]);
    assert_eq!(p["session"], "s");
    assert_eq!(p["items"], json!([]));
    publish(&lab, "s", None);
    error(&lab, &[], 1, "transcript_unreadable");
    let path = lab.root.path().join("new.jsonl");
    let mut f = fs::File::create(&path).unwrap();
    publish(&lab, "new", Some(&path));
    error(&lab, &[], 1, "transcript_unreadable");
    start(&lab, "new");
    for mut row in [begin(1, "t"), message(2, "t", "new")] {
        row["sessionId"] = json!("new");
        writeln!(f, "{row}").unwrap();
    }
    let new = after(&lab, &p);
    assert_eq!(new["reset"], true);
    assert_eq!(new["session"], "new");
    assert_eq!(new["items"][0]["text"], "new");
}

#[test]
fn review_images_steering_and_shell_command() {
    let (lab, mut f) = session();
    append(
        &mut f,
        &[
            event(
                1,
                "turn.started",
                json!({"turn":{"id":"t","review":"Review patch"}}),
            ),
            done(
                2,
                "t",
                json!({"type":"userMessage","id":"u","content":[{"type":"text","text":"materials"}]}),
            ),
            event(3, "item.delta", json!({"turnId":"t"})),
            done(
                4,
                "t",
                json!({"type":"reasoning","id":"r","durationMs":1250}),
            ),
            done(
                5,
                "t",
                json!({"type":"userMessage","id":"u2","content":[
                    {"type":"text","text":"one"},{"type":"localImage"},
                    {"type":"text","text":"two"},{"type":"localImage"}]}),
            ),
            done(6, "t", json!({"type":"userMessage","id":"u3","content":[]})),
            done(7, "t", json!({"type":"reasoning","id":"r2"})),
            done(
                8,
                "t",
                json!({"type":"agentMessage","id":"a","text":"half","status":"interrupted"}),
            ),
            event(
                9,
                "turn.completed",
                json!({"turn":{"id":"t","status":"interrupted"}}),
            ),
            done(
                10,
                "t",
                json!({"type":"backgroundEvent","id":"b","text":"hidden"}),
            ),
            begin(11, "shell"),
            done(
                12,
                "shell",
                json!({"type":"commandExecution","id":"c","command":"echo hi","source":"userShell",
                    "status":"completed","aggregatedOutput":"hi"}),
            ),
            end(13, "shell"),
        ],
    );
    let items = &page(&lab, &[])["items"];
    assert_eq!(items.as_array().unwrap().len(), 8);
    assert_eq!(items[0]["text"], "Review patch");
    assert_eq!(items[1]["kind"], "thinking");
    assert_eq!(items[1]["seconds"], 1.25);
    assert_eq!(items[2]["text"], "one\ntwo");
    assert_eq!(items[2]["images"], 2);
    assert_eq!(items[3]["kind"], "other");
    assert!(items[4]["seconds"].is_null());
    assert_eq!(items[5]["text"], "half");
    assert_eq!(items[6]["event"], "interrupted");
    assert_eq!(items[7]["kind"], "command");
    assert_eq!(items[7]["source"], "shell");
    assert_eq!(items[7]["text"], "echo hi");
    assert_eq!(detail(&lab, &items[7])["output"]["text"], "hi");
}

#[test]
fn broken_partial_and_shortened_file() {
    let (lab, mut f) = session();
    append(&mut f, &[begin(1, "t"), message(2, "t", "first")]);
    write!(f, "broken\n{}", message(3, "t", "last")).unwrap();
    let p = page(&lab, &[]);
    assert_eq!(p["items"].as_array().unwrap().len(), 1);
    writeln!(f).unwrap();
    let delta = after(&lab, &p);
    assert_eq!(delta["items"][0]["text"], "last");
    f.set_len(0).unwrap();
    let empty = after(&lab, &delta);
    assert_eq!(empty["reset"], true);
    assert_eq!(empty["items"], json!([]));
}

#[test]
fn second_start_completion_and_unfinished_tools_keep_their_ids() {
    let (lab, mut f) = session();
    append(
        &mut f,
        &[
            begin(1, "t"),
            started(
                2,
                json!({"type":"commandExecution","id":"a","command":"before"}),
            ),
        ],
    );
    let p = page(&lab, &[]);
    let id = &p["items"][0]["id"];
    assert_eq!(p["items"][0]["status"], "running");
    append(
        &mut f,
        &[started(
            3,
            json!({"type":"commandExecution","id":"a","command":"after"}),
        )],
    );
    let second = after(&lab, &p);
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    assert_eq!(second["items"][0]["id"], *id);
    assert_eq!(second["items"][0]["target"], "after");
    append(
        &mut f,
        &[
            started(4, json!({"type":"fileRead","id":"b","path":"src"})),
            done(
                5,
                "t",
                json!({"type":"commandExecution","id":"a","command":"after","status":"failed","aggregatedOutput":"bad"}),
            ),
            done(
                6,
                "t",
                json!({"type":"webSearch","id":"q","status":"blocked","query":"term"}),
            ),
            started(
                7,
                json!({"type":"commandExecution","id":"x","command":"test"}),
            ),
            done(
                8,
                "t",
                json!({"type":"commandExecution","id":"x","command":"test","status":"completed","durationMs":250}),
            ),
            done(
                9,
                "t",
                json!({"type":"commandExecution","id":"y","status":"declined","durationMs":0}),
            ),
        ],
    );
    let delta = page(
        &lab,
        &["--after", second["after"].as_str().unwrap(), "--limit", "1"],
    );
    assert_eq!(delta["more"], true);
    let run = &delta["items"][0];
    assert_eq!(run["id"], *id);
    assert_eq!(run["status"], "failed");
    assert_eq!(run["seconds"], 1.0);
    assert_eq!(detail(&lab, run)["output"]["text"], "bad");
    let rest = after(&lab, &delta);
    assert_eq!(rest["items"][0]["status"], "running");
    assert_eq!(rest["items"][0]["action"], "read");
    assert_eq!(rest["items"][1]["target"], "term");
    assert_eq!(rest["items"][1]["status"], "failed");
    assert!(rest["items"][1]["seconds"].is_null());
    assert_eq!(rest["items"][2]["seconds"], 0.25);
    assert_eq!(rest["items"][3]["status"], "failed");
    assert!(rest["items"][3]["seconds"].is_null());
    append(
        &mut f,
        &[event(
            10,
            "turn.completed",
            json!({"turn":{"id":"t","status":"interrupted"}}),
        )],
    );
    let closed = after(&lab, &rest);
    assert_eq!(closed["items"].as_array().unwrap().len(), 2);
    assert_eq!(closed["items"][0]["id"], rest["items"][0]["id"]);
    assert_eq!(closed["items"][0]["status"], "unknown");
    assert_eq!(closed["items"][1]["event"], "interrupted");
    assert_eq!(after(&lab, &closed)["items"], json!([]));
}

#[test]
fn compaction_and_failed_turn() {
    let (lab, mut f) = session();
    append(
        &mut f,
        &[
            begin(1, "t"),
            done(
                2,
                "t",
                json!({"type":"contextCompaction","id":"a","afterTokens":123}),
            ),
            end(3, "t"),
            begin(4, "u"),
            done(5, "u", json!({"type":"contextCompaction","id":"b"})),
            event(
                6,
                "turn.completed",
                json!({"turn":{"id":"u","status":"failed","error":{"message":"oops"}}}),
            ),
        ],
    );
    let items = &page(&lab, &[])["items"];
    assert_eq!(items.as_array().unwrap().len(), 2);
    assert_eq!(items[0]["event"], "compacted");
    assert_eq!(items[1]["event"], "error");
    assert_eq!(items[1]["text"], "oops");
}

#[test]
fn edits_by_file_only_count_complete_applied_diffs() {
    let (lab, mut f) = session();
    let a = json!({"path":"a","kind":{"type":"update"},"diff":"--- a\n+++ a\n@@ -1 +1,2 @@\n-old\n+new\n+[truncated 5 bytes]\n"});
    let b = json!({"path":"b","kind":{"type":"add"},"diff":"--- /dev/null\n+++ b\n@@ -0,0 +1,3 @@\n+first\n[truncated 5 bytes]\n+last\n"});
    append(
        &mut f,
        &[
            begin(1, "t"),
            started(2, json!({"type":"fileChange","id":"e","changes":[a,b]})),
        ],
    );
    let p = page(&lab, &[]);
    append(
        &mut f,
        &[
            done(
                3,
                "t",
                json!({"type":"fileChange","id":"e","status":"completed","changes":[a,b]}),
            ),
            done(
                4,
                "t",
                json!({"type":"fileChange","id":"f","status":"failed","changes":[a]}),
            ),
        ],
    );
    let items = &after(&lab, &p)["items"];
    assert_eq!(items.as_array().unwrap().len(), 3);
    assert_eq!(items[0]["id"], p["items"][0]["id"]);
    assert_eq!(items[0]["target"], "a");
    assert_eq!(items[0]["added"], 2);
    assert_eq!(items[0]["removed"], 1);
    assert_eq!(
        detail(&lab, &items[0])["changes"][0]["old"]["text"],
        "old\n"
    );
    assert_eq!(items[1]["target"], "b");
    assert!(items[1]["added"].is_null() && items[1]["removed"].is_null());
    let change = &detail(&lab, &items[1])["changes"][0];
    assert_eq!(change["new"]["truncated"], true);
    assert!(change["new"]["text"].as_str().unwrap().contains("last"));
    assert_eq!(items[2]["status"], "failed");
    assert!(items[2]["added"].is_null() && items[2]["removed"].is_null());
    assert!(detail(&lab, &items[2])["changes"].is_null());
}

fn background(seq: u64, id: &str, running: bool, code: Option<i32>) -> Value {
    event(
        seq,
        "backgroundCommand.updated",
        json!({"command":{
            "itemId":id,"running":running,"startedAt":500,"completedAt":(!running).then_some(5500),"exitCode":code
        }}),
    )
}

#[test]
fn background_updates_before_and_after_completion_and_outside_the_turn() {
    let (lab, mut f) = session();
    let command = |id: &str| {
        json!({"type":"commandExecution","id":id,"command":"check",
        "durationMs":100,"status":"completed","aggregatedOutput":"initial"})
    };
    append(
        &mut f,
        &[
            begin(1, "t"),
            started(
                2,
                json!({"type":"commandExecution","id":"a","command":"check"}),
            ),
            background(3, "a", true, None),
            done(4, "t", command("a")),
            done(5, "t", command("b")),
            background(6, "b", false, Some(2)),
            done(7, "t", command("c")),
            end(8, "t"),
            begin(9, "u"),
            message(10, "u", "later"),
            end(11, "u"),
        ],
    );
    let p = page(&lab, &[]);
    let items = &p["items"];
    assert_eq!(items[0]["status"], "running");
    assert!(items[0]["seconds"].is_null());
    assert_eq!(items[1]["status"], "failed");
    assert_eq!(items[1]["seconds"], 5.0);
    append(
        &mut f,
        &[
            background(12, "a", false, Some(0)),
            background(13, "c", false, None),
        ],
    );
    let delta = after(&lab, &p);
    let updated = &delta["items"];
    assert_eq!(updated.as_array().unwrap().len(), 2);
    assert_eq!(updated[0]["id"], items[0]["id"]);
    assert_eq!(updated[0]["status"], "ok");
    assert_eq!(updated[0]["seconds"], 5.0);
    assert_eq!(
        detail(&lab, &updated[0])["output"],
        json!({"text":"initial","truncated":true})
    );
    assert_eq!(updated[1]["id"], items[2]["id"]);
    assert_eq!(updated[1]["status"], "unknown");
    assert_eq!(after(&lab, &delta)["items"], json!([]));
}

#[test]
fn rewinds_to_a_rewind_record_and_retraction_reset_and_page_to_root() {
    let (lab, mut f) = session();
    append(
        &mut f,
        &[
            begin(1, "a"),
            message(2, "a", "root"),
            end(3, "a"),
            begin(4, "b"),
            message(5, "b", "old"),
            end(6, "b"),
        ],
    );
    let old = page(&lab, &["--limit", "1"]);
    append(
        &mut f,
        &[
            event(
                7,
                "session.rewound",
                json!({"rewindConversation":true,"beforeTurnId":"b","record":{"id":"first"}}),
            ),
            begin(8, "c"),
            message(9, "c", "middle"),
            end(10, "c"),
        ],
    );
    let middle = after(&lab, &old);
    assert_eq!(middle["reset"], true);
    assert_eq!(middle["items"].as_array().unwrap().len(), 2);
    assert_eq!(middle["items"][1]["text"], "middle");
    append(
        &mut f,
        &[
            event(
                11,
                "session.rewound",
                json!({"rewindConversation":true,"beforeTurnId":"first","record":{"id":"second"}}),
            ),
            begin(12, "d"),
            message(13, "d", "new"),
            end(14, "d"),
        ],
    );
    let p = after(&lab, &middle);
    assert_eq!(p["reset"], true);
    assert_eq!(p["items"].as_array().unwrap().len(), 2);
    assert_eq!(p["items"][0]["text"], "root");
    assert_eq!(p["items"][1]["text"], "new");
    let before = |p: &Value| {
        page(
            &lab,
            &["--before", p["before"].as_str().unwrap(), "--limit", "1"],
        )
    };
    let latest = before(&old);
    assert_eq!(latest["reset"], true);
    assert_eq!(latest["items"], json!([p["items"][1]]));
    let root = before(&latest);
    assert_eq!(root["items"], json!([p["items"][0]]));
    assert!(root["before"].is_null());
    error(
        &lab,
        &["--item", old["items"][0]["id"].as_str().unwrap()],
        1,
        "item_not_found",
    );
    append(&mut f, &[begin(15, "e"), message(16, "e", "withdraw")]);
    let open = after(&lab, &p);
    assert_eq!(open["items"][0]["text"], "withdraw");
    append(
        &mut f,
        &[event(17, "turn.retracted", json!({"turnId":"e"}))],
    );
    let retracted = after(&lab, &open);
    assert_eq!(retracted["reset"], true);
    assert_eq!(retracted["items"], p["items"]);
}
