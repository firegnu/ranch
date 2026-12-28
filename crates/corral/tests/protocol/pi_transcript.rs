use super::{Lab, detail, error, page};
use serde_json::{Value, json};
use std::{fs, io::Write};

fn event(lab: &Lab, session: &str, ev: &str) {
    let instance = &lab.json(&["status", "lab/main"])["instance"];
    let row = json!({"v":2,"inst":instance,"adapter":"pi","ev":ev,"t":123.0,
        "session_id":session,"cwd":"/tmp","event":{}});
    let mut events = fs::OpenOptions::new()
        .append(true)
        .open(lab.root.path().join("pens/lab/main/events"))
        .unwrap();
    writeln!(events, "{row}").unwrap();
}

fn start() -> Lab {
    let lab = Lab::new();
    lab.recognized_as("pi");
    event(&lab, "s", "session_start");
    lab
}

fn file(lab: &Lab, session: &str) -> fs::File {
    let dir = lab.root.path().join(".pi/agent/sessions/--elsewhere--");
    fs::create_dir_all(&dir).unwrap();
    let mut file = fs::File::create(dir.join(format!("2024-01-01_{session}.jsonl"))).unwrap();
    writeln!(
        file,
        "{}",
        json!({"type":"session","version":3,"id":session})
    )
    .unwrap();
    file
}

fn row(id: &str, parent: &str, mut value: Value) -> Value {
    if value["role"].is_string() {
        value = json!({"type":"message","message":value});
    }
    value["id"] = json!(id);
    value["parentId"] = json!((!parent.is_empty()).then_some(parent));
    value["timestamp"] = json!("2024-01-01T00:00:01.100Z");
    value
}

fn user(id: &str, parent: &str, text: &str) -> Value {
    row(id, parent, json!({"role":"user","content":text}))
}

fn after(lab: &Lab, p: &Value) -> Value {
    page(lab, &["--after", p["after"].as_str().unwrap()])
}

#[test]
fn current_model_follows_the_selected_branch() {
    let lab = start();
    let mut f = file(&lab, "s");
    for entry in [
        row("a", "", json!({"type":"model_change","modelId":"first"})),
        row(
            "b",
            "a",
            json!({"type":"thinking_level_change","thinkingLevel":"medium"}),
        ),
        user("c", "b", "keep"),
    ] {
        writeln!(f, "{entry}").unwrap();
    }
    let first = page(&lab, &[]);
    for entry in [
        row("d", "c", json!({"type":"model_change","modelId":"second"})),
        user("e", "d", "discard"),
    ] {
        writeln!(f, "{entry}").unwrap();
    }
    let changed = after(&lab, &first);
    assert_eq!(changed["model"], "second");
    assert_eq!(changed["effort"], "medium");
    writeln!(f, "{}", user("f", "c", "new branch")).unwrap();
    let rewound = after(&lab, &changed);
    assert_eq!(rewound["reset"], true);
    assert_eq!(rewound["model"], "first");
    assert_eq!(rewound["effort"], "medium");
}

#[test]
fn current_model_at_the_start_of_a_long_session_survives_polling_and_paging() {
    let lab = start();
    let mut f = file(&lab, "s");
    let model = row("m", "", json!({"type":"model_change","modelId":"start"}));
    let effort = row(
        "0",
        "m",
        json!({"type":"thinking_level_change","thinkingLevel":"low"}),
    );
    writeln!(f, "{model}\n{effort}").unwrap();
    let text = "x".repeat(4096);
    for i in 1..=256 {
        writeln!(f, "{}", user(&i.to_string(), &(i - 1).to_string(), &text)).unwrap();
    }
    let last = page(&lab, &["--limit", "1"]);
    let poll = after(&lab, &last);
    assert_eq!(poll["items"], json!([]));
    let older = page(&lab, &["--before", last["before"].as_str().unwrap()]);
    for p in [last, poll, older] {
        assert_eq!(p["reset"], false);
        assert_eq!(p["model"], "start");
        assert_eq!(p["effort"], "low");
    }
}

#[test]
fn missing_until_first_message_and_switching_sessions() {
    let lab = start();
    assert_eq!(
        lab.json(&["status", "lab/main"])["supports"]["transcript"],
        true
    );
    let empty = page(&lab, &[]);
    assert_eq!(empty["session"], "s");
    assert_eq!(empty["items"], json!([]));
    writeln!(file(&lab, "other_s"), "{}", user("a", "", "unrelated")).unwrap();
    event(&lab, "s", "before_agent_start");
    assert_eq!(after(&lab, &empty)["items"], json!([]));
    event(&lab, "s", "agent_settled");
    error(&lab, &[], 1, "transcript_unreadable");
    writeln!(file(&lab, "s"), "{}", user("a", "", "first")).unwrap();
    let first = after(&lab, &empty);
    assert_eq!(first["reset"], true);
    assert_eq!(first["items"][0]["text"], "first");
    event(&lab, "next", "session_start");
    let new = after(&lab, &first);
    assert_eq!(new["reset"], true);
    assert_eq!(new["session"], "next");
    assert_eq!(new["items"], json!([]));
    writeln!(file(&lab, "next"), "{}", user("a", "", "other")).unwrap();
    let other = after(&lab, &new);
    assert_eq!(other["reset"], true);
    assert_eq!(other["items"][0]["text"], "other");
}

#[test]
fn parallel_results_update_calls_by_id_and_only_use_recorded_durations() {
    let lab = start();
    event(&lab, "s", "before_agent_start");
    let mut f = file(&lab, "s");
    let call = row(
        "a",
        "",
        json!({"role":"assistant","stopReason":"toolUse","content":[
            {"type":"thinking","thinking":"hidden"},
            {"type":"text","text":"checking"},
            {"type":"toolCall","id":"x","name":"bash","arguments":{"command":"check"}},
            {"type":"toolCall","id":"y","name":"read","arguments":{"path":"src"}},
            {"type":"toolCall","id":"z","name":"extra","arguments":{}}
        ]}),
    );
    writeln!(f, "{call}").unwrap();
    let p = page(&lab, &[]);
    let items = &p["items"];
    assert_eq!(items[0]["kind"], "thinking");
    assert!(items[0]["seconds"].is_null());
    assert!(!p.to_string().contains("hidden"));
    assert_eq!(items[1]["text"], "checking");
    assert_eq!(items[2]["target"], "check");
    assert_eq!(items[2]["action"], "run");
    assert_eq!(items[3]["target"], "src");
    assert_eq!(items[3]["action"], "read");
    assert_eq!(items[4]["action"], "other");
    for i in 2..5 {
        assert_eq!(items[i]["status"], "running");
    }
    let y = row(
        "b",
        "a",
        json!({"role":"toolResult","toolCallId":"y","isError":true,"durationMs":11}),
    );
    let x = row(
        "c",
        "b",
        json!({"role":"toolResult","toolCallId":"x","durationMs":8000,
        "details":{"fullOutputPath":"hidden"},"content":[{"type":"text","text":"out"}]}),
    );
    writeln!(f, "{y}\n{x}").unwrap();
    let delta = after(&lab, &p);
    assert_eq!(delta["reset"], false);
    let done = &delta["items"];
    assert_eq!(done.as_array().unwrap().len(), 2);
    assert_eq!(done[0]["id"], items[2]["id"]);
    assert_eq!(done[0]["status"], "ok");
    assert_eq!(done[0]["seconds"], 8.0);
    assert_eq!(
        detail(&lab, &done[0])["output"],
        json!({"text":"out","truncated":true})
    );
    assert_eq!(done[1]["id"], items[3]["id"]);
    assert_eq!(done[1]["status"], "failed");
    assert_eq!(done[1]["seconds"], 0.011);
    event(&lab, "s", "agent_settled");
    let stopped = after(&lab, &delta);
    assert_eq!(stopped["items"].as_array().unwrap().len(), 1);
    assert_eq!(stopped["items"][0]["id"], items[4]["id"]);
    assert_eq!(stopped["items"][0]["status"], "unknown");
}

#[test]
fn edit_counts_patch_hunks_and_write_has_only_new_content() {
    let lab = start();
    let mut f = file(&lab, "s");
    let a = row(
        "a",
        "",
        json!({"role":"assistant","stopReason":"toolUse","content":[
            {"type":"toolCall","id":"e","name":"edit","arguments":{"path":"x","edits":[
                {"oldText":"old","newText":"new\nmore"},{"oldText":"--a","newText":"++b"}]}},
            {"type":"toolCall","id":"w","name":"write","arguments":{"path":"y","content":"full"}}
        ]}),
    );
    let patch =
        "--- x\n+++ x\n@@ -1,2 +1,3 @@\n keep\n-old\n+new\n+more\n@@ -9 +10 @@\n---a\n+++b\n";
    let e = row(
        "b",
        "a",
        json!({"role":"toolResult","toolCallId":"e","details":{"patch":patch}}),
    );
    let w = row("c", "b", json!({"role":"toolResult","toolCallId":"w"}));
    writeln!(f, "{a}\n{e}\n{w}").unwrap();
    let p = page(&lab, &[]);
    let edit = &p["items"][0];
    assert_eq!(edit["action"], "edit");
    assert_eq!(edit["added"], 3);
    assert_eq!(edit["removed"], 2);
    assert!(edit["seconds"].is_null());
    let changes = &detail(&lab, edit)["changes"];
    assert_eq!(changes[0]["file"], "x");
    assert_eq!(changes[0]["old"]["text"], "keep\nold\n--a\n");
    assert_eq!(changes[0]["new"]["text"], "keep\nnew\nmore\n++b\n");
    let write = &p["items"][1];
    assert_eq!(write["action"], "edit");
    assert!(write["added"].is_null() && write["removed"].is_null());
    let changes = &detail(&lab, write)["changes"];
    assert_eq!(changes[0]["file"], "y");
    assert!(changes[0]["old"].is_null());
    assert_eq!(changes[0]["new"]["text"], "full");
}

#[test]
fn steering_images_commands_and_incomplete_lines() {
    let lab = start();
    let mut f = file(&lab, "s");
    let skill = "<skill name=\"demo\" location=\"/tmp/demo\">\nhidden\n</skill>";
    for entry in [
        user("a", "", &format!("{skill}\n\narg")),
        row(
            "b",
            "a",
            json!({"role":"assistant","content":[{"type":"text","text":"hi"}]}),
        ),
        row(
            "c",
            "b",
            json!({"role":"user","content":[{"type":"text","text":"more"},{"type":"image","data":"hidden"}]}),
        ),
        row(
            "d",
            "c",
            json!({"role":"bashExecution","command":"pwd","output":"here"}),
        ),
        row(
            "e",
            "d",
            json!({"role":"bashExecution","command":"ls","output":"files","excludeFromContext":true}),
        ),
        row("f", "e", json!({"type":"custom_message","display":false})),
        row("g", "f", json!({"role":"system","content":"hidden"})),
        row("h", "g", json!({"type":"custom_message","display":true})),
    ] {
        writeln!(f, "{entry}").unwrap();
    }
    let literal = format!("explain {skill}");
    write!(f, "bad line\n{}", user("i", "h", &literal)).unwrap();
    let p = page(&lab, &[]);
    assert!(!p.to_string().contains("hidden"));
    let items = &p["items"];
    assert_eq!(items.as_array().unwrap().len(), 6);
    assert_eq!(items[0]["kind"], "command");
    assert_eq!(items[0]["source"], "slash");
    assert_eq!(items[0]["text"], "/skill:demo arg");
    assert_eq!(items[2]["kind"], "user");
    assert_eq!(items[2]["text"], "more");
    assert_eq!(items[2]["images"], 1);
    assert_eq!(items[3]["source"], "shell");
    assert_eq!(items[3]["text"], "pwd");
    assert_eq!(detail(&lab, &items[3])["output"]["text"], "here");
    assert_eq!(items[4]["source"], "shell");
    assert_eq!(items[5]["kind"], "other");
    writeln!(f).unwrap();
    let delta = after(&lab, &p);
    assert_eq!(delta["items"].as_array().unwrap().len(), 1);
    assert_eq!(delta["items"][0]["kind"], "user");
    assert_eq!(delta["items"][0]["text"], literal);
}

#[test]
fn retries_are_hidden_and_final_error_appears_only_when_settled() {
    let lab = start();
    event(&lab, "s", "before_agent_start");
    let mut f = file(&lab, "s");
    for entry in [
        row(
            "a",
            "",
            json!({"role":"assistant","stopReason":"aborted","content":[]}),
        ),
        user("b", "a", "retry"),
        row(
            "c",
            "b",
            json!({"role":"assistant","stopReason":"error","errorMessage":"temporary","content":[]}),
        ),
        row(
            "d",
            "c",
            json!({"type":"context_edit","targetId":"c","replacement":null}),
        ),
        row(
            "e",
            "d",
            json!({"role":"assistant","stopReason":"stop","content":[{"type":"text","text":"ok"}]}),
        ),
        row("f", "e", json!({"type":"compaction"})),
        user("g", "f", "again"),
        row(
            "call",
            "g",
            json!({"role":"assistant","stopReason":"toolUse","content":[
                {"type":"toolCall","id":"lost","name":"find","arguments":{"path":"src"}}
            ]}),
        ),
        row(
            "h",
            "call",
            json!({"role":"assistant","stopReason":"error","errorMessage":"final","content":[]}),
        ),
    ] {
        writeln!(f, "{entry}").unwrap();
    }
    let p = page(&lab, &[]);
    let items = &p["items"];
    assert_eq!(items.as_array().unwrap().len(), 6);
    assert_eq!(items[0]["event"], "interrupted");
    assert_eq!(items[2]["text"], "ok");
    assert_eq!(items[3]["event"], "compacted");
    assert_eq!(items[5]["status"], "running");
    event(&lab, "s", "agent_settled");
    let delta = after(&lab, &p);
    assert_eq!(delta["items"].as_array().unwrap().len(), 2);
    assert_eq!(delta["items"][0]["id"], items[5]["id"]);
    assert_eq!(delta["items"][0]["status"], "unknown");
    assert_eq!(delta["items"][1]["event"], "error");
    assert_eq!(delta["items"][1]["text"], "final");
    assert_eq!(after(&lab, &delta)["items"], json!([]));
    assert_eq!(page(&lab, &[])["items"].as_array().unwrap().len(), 7);
}

#[test]
fn tree_rewind_resets_both_cursors_and_pages_only_the_active_branch() {
    let lab = start();
    let mut f = file(&lab, "s");
    for entry in [
        user("a", "", "first"),
        user("b", "a", "kept"),
        user("c", "b", "dropped"),
    ] {
        writeln!(f, "{entry}").unwrap();
    }
    let old = page(&lab, &["--limit", "1"]);
    let summary = row("d", "b", json!({"type":"branch_summary","fromId":"c"}));
    writeln!(f, "{summary}\n{}", user("e", "d", "new")).unwrap();
    assert_eq!(after(&lab, &old)["reset"], true);
    let mut p = page(
        &lab,
        &["--before", old["before"].as_str().unwrap(), "--limit", "1"],
    );
    assert_eq!(p["reset"], true);
    assert_eq!(p["items"][0]["text"], "new");
    for (key, value) in [("kind", "other"), ("text", "kept"), ("text", "first")] {
        p = page(
            &lab,
            &["--before", p["before"].as_str().unwrap(), "--limit", "1"],
        );
        assert_eq!(p["reset"], false);
        assert_eq!(p["items"][0][key], value);
    }
    assert!(p["before"].is_null());
    error(
        &lab,
        &["--item", old["items"][0]["id"].as_str().unwrap()],
        1,
        "item_not_found",
    );
}
