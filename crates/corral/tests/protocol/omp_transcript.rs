use super::{Lab, detail, error, page};
use serde_json::{Value, json};
use std::{fs, io::Write, os::unix::fs::FileExt, path::PathBuf};

fn event(lab: &Lab, session: &str, ev: &str) {
    let instance = &lab.json(&["status", "lab/main"])["instance"];
    let row = json!({"v":2,"inst":instance,"adapter":"omp","ev":ev,"t":123.0,
        "session_id":session,"cwd":"/tmp","has_ui":true,"event":{}});
    let mut events = fs::OpenOptions::new()
        .append(true)
        .open(lab.root.path().join("pens/lab/main/events"))
        .unwrap();
    writeln!(events, "{row}").unwrap();
}

fn start() -> Lab {
    let lab = Lab::new();
    lab.recognized_as("omp");
    event(&lab, "s", "session_start");
    lab
}

fn session_path(lab: &Lab, session: &str) -> PathBuf {
    let dir = lab.root.path().join(".omp/agent/sessions/--elsewhere--");
    fs::create_dir_all(&dir).unwrap();
    dir.join(format!("2024-01-01_{session}.jsonl"))
}

fn file(lab: &Lab, session: &str) -> fs::File {
    let mut f = fs::File::create(session_path(lab, session)).unwrap();
    writeln!(f, "{:255}", json!({"type":"title","title":"a"}).to_string()).unwrap();
    writeln!(f, "{}", json!({"type":"session","id":session})).unwrap();
    f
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
    row(
        id,
        parent,
        json!({"role":"user","content":[{"type":"text","text":text}]}),
    )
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
fn current_model_keeps_the_provider_prefix() {
    let lab = start();
    let mut f = file(&lab, "s");
    let reply = row(
        "a",
        "",
        json!({"role":"assistant","provider":"one","model":"first",
            "content":[{"type":"text","text":"reply"}]}),
    );
    writeln!(f, "{reply}").unwrap();
    let first = page(&lab, &[]);
    assert_eq!(first["model"], "one/first");
    for entry in [
        row(
            "b",
            "a",
            json!({"type":"model_change","model":"two/second"}),
        ),
        row(
            "c",
            "b",
            json!({"type":"thinking_level_change","thinkingLevel":"high"}),
        ),
    ] {
        writeln!(f, "{entry}").unwrap();
    }
    let changed = after(&lab, &first);
    assert_eq!(changed["model"], "two/second");
    assert_eq!(changed["effort"], "high");
}

#[test]
fn missing_empty_and_switched_sessions() {
    let lab = start();
    assert_eq!(
        lab.json(&["status", "lab/main"])["supports"]["transcript"],
        true
    );
    writeln!(file(&lab, "other_s"), "{}", user("a", "", "unrelated")).unwrap();
    event(&lab, "s", "before_agent_start");
    assert_eq!(page(&lab, &[])["items"], json!([]));
    event(&lab, "s", "agent_end");
    error(&lab, &[], 1, "transcript_unreadable");
    writeln!(file(&lab, "s"), "{}", user("a", "", "first")).unwrap();
    let p = page(&lab, &[]);
    assert_eq!(p["items"][0]["text"], "first");
    event(&lab, "next", "session_switch");
    file(&lab, "next");
    let new = after(&lab, &p);
    assert_eq!(new["reset"], true);
    assert_eq!(new["session"], "next");
    assert_eq!(new["items"], json!([]));
}

#[test]
fn background_entries_keep_the_leaf_and_only_real_rewinds_reset() {
    let lab = start();
    let mut f = file(&lab, "s");
    // Keep the editable title outside the cursor's 4096-byte tail.
    let first = "first".repeat(1000);
    writeln!(f, "{}", user("a", "", &first)).unwrap();
    let p = page(&lab, &[]);
    let reply = row(
        "b",
        "a",
        json!({"role":"assistant","content":[{"type":"text","text":"reply"}]}),
    );
    let usage = row("c", "a", json!({"type":"model_usage","activeLeafId":"b"}));
    writeln!(f, "{reply}\n{usage}").unwrap();
    f.write_all_at(
        format!("{:255}", json!({"type":"title","title":"b"}).to_string()).as_bytes(),
        0,
    )
    .unwrap();
    let delta = after(&lab, &p);
    assert_eq!(delta["reset"], false);
    assert_eq!(delta["items"][0]["text"], "reply");
    let kept = row("d", "b", json!({"type":"model_usage"}));
    writeln!(f, "{kept}\n{}", user("e", "d", "dropped")).unwrap();
    let old = after(&lab, &delta);
    assert_eq!(old["reset"], false);
    assert_eq!(old["items"].as_array().unwrap().len(), 1);
    assert_eq!(before(&lab, &old)["items"][0]["text"], "reply");
    let summary = row("f", "d", json!({"type":"branch_summary","summary":"short"}));
    writeln!(f, "{summary}\n{}", user("g", "f", "new")).unwrap();
    assert_eq!(after(&lab, &old)["reset"], true);
    let mut p = before(&lab, &old);
    assert_eq!(p["reset"], true);
    assert_eq!(p["items"][0]["text"], "new");
    for (key, value) in [
        ("kind", "other"),
        ("text", "reply"),
        ("text", first.as_str()),
    ] {
        p = before(&lab, &p);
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

#[test]
fn rewrite_invalidates_cursors_even_when_the_tail_is_unchanged() {
    let lab = start();
    let path = session_path(&lab, "s");
    let tmp = path.with_extension("tmp");
    writeln!(
        file(&lab, "s"),
        "{}\n{}",
        user("a", "", "old"),
        user("b", "a", &"x".repeat(5000))
    )
    .unwrap();
    let p = page(&lab, &["--limit", "1"]);
    let new = fs::read_to_string(&path).unwrap().replace("old", "new");
    fs::write(&tmp, new).unwrap();
    fs::rename(tmp, path).unwrap();
    let reset = after(&lab, &p);
    assert_eq!(reset["reset"], true);
    assert_eq!(reset["items"].as_array().unwrap().len(), 2);
    assert_eq!(reset["items"][0]["text"], "new");
    assert_eq!(reset["items"][1]["text"], "x".repeat(5000));
    assert_eq!(before(&lab, &p)["reset"], true);
    assert_eq!(after(&lab, &reset)["items"], json!([]));
}

#[test]
fn parallel_calls_keep_ids_and_use_individual_start_and_finish_times() {
    let lab = start();
    event(&lab, "s", "before_agent_start");
    let mut f = file(&lab, "s");
    for entry in [
        row(
            "a",
            "",
            json!({"type":"custom","customType":"tool_execution_start","data":{"toolCallId":"x","startedAt":"2024-01-01T00:00:00.100Z"}}),
        ),
        row(
            "b",
            "a",
            json!({"role":"assistant","stopReason":"toolUse","content":[
                {"type":"thinking","thinking":"hidden"},
                {"type":"toolCall","id":"x","name":"bash","arguments":{"command":"check"}},
                {"type":"toolCall","id":"y","name":"glob","arguments":{"path":"src"}},
                {"type":"toolCall","id":"z","name":"unknown","arguments":{}}
            ]}),
        ),
        row(
            "c",
            "b",
            json!({"type":"custom","customType":"tool_execution_start","data":{"toolCallId":"y","startedAt":"2024-01-01T00:00:00.200Z"}}),
        ),
    ] {
        writeln!(f, "{entry}").unwrap();
    }
    let p = page(&lab, &[]);
    let items = &p["items"];
    assert_eq!(items[0]["kind"], "thinking");
    assert!(items[0]["seconds"].is_null());
    assert!(!p.to_string().contains("hidden"));
    assert_eq!(items[1]["target"], "check");
    assert_eq!(items[1]["action"], "run");
    assert_eq!(items[2]["action"], "read");
    for i in 1..=3 {
        assert_eq!(items[i]["status"], "running");
    }
    let y = row(
        "d",
        "c",
        json!({"role":"toolResult","toolCallId":"y","timestamp":1704067200250_i64,"isError":true}),
    );
    let x = row(
        "e",
        "d",
        json!({"role":"toolResult","toolCallId":"x","timestamp":1704067202100_i64,
        "content":[{"type":"text","text":"out"}],"details":{"meta":{"truncation":{"artifactId":"saved"}}}}),
    );
    writeln!(f, "{y}\n{x}").unwrap();
    let delta = after(&lab, &p);
    let done = &delta["items"];
    assert_eq!(done.as_array().unwrap().len(), 2);
    assert_eq!(done[0]["id"], items[1]["id"]);
    assert_eq!(done[0]["status"], "ok");
    assert_eq!(done[0]["seconds"], 2.0);
    assert_eq!(
        detail(&lab, &done[0])["output"],
        json!({"text":"out","truncated":true})
    );
    assert_eq!(done[1]["id"], items[2]["id"]);
    assert_eq!(done[1]["status"], "failed");
    assert_eq!(done[1]["seconds"], 0.05);
    event(&lab, "s", "agent_end");
    let stopped = after(&lab, &delta);
    assert_eq!(stopped["items"].as_array().unwrap().len(), 1);
    assert_eq!(stopped["items"][0]["id"], items[3]["id"]);
    assert_eq!(stopped["items"][0]["status"], "unknown");
}

#[test]
fn numbered_diff_write_and_device() {
    let lab = start();
    let mut f = file(&lab, "s");
    let diff = " 1|keep\n-2|old\n+2|new\n+3|more\n\n-10|--a\n+11|++b|c";
    for entry in [
        row(
            "a",
            "",
            json!({"role":"assistant","content":[
                {"type":"toolCall","id":"e","name":"edit","arguments":{"path":"x","old_string":"old","new_string":"new\nmore"}},
                {"type":"toolCall","id":"w","name":"write","arguments":{"path":"y","content":"full"}},
                {"type":"toolCall","id":"d","name":"write","arguments":{"path":"xd://device","content":"action"}}
            ]}),
        ),
        row(
            "b",
            "a",
            json!({"role":"toolResult","toolCallId":"e","details":{"diff":diff}}),
        ),
        row("c", "b", json!({"role":"toolResult","toolCallId":"w"})),
        row(
            "d",
            "c",
            json!({"role":"toolResult","toolCallId":"d","details":{"xdev":{}}}),
        ),
    ] {
        writeln!(f, "{entry}").unwrap();
    }
    let items = &page(&lab, &[])["items"];
    let edit = &items[0];
    assert_eq!(edit["target"], "x");
    assert_eq!(edit["added"], 3);
    assert_eq!(edit["removed"], 2);
    assert!(edit["seconds"].is_null());
    let change = &detail(&lab, edit)["changes"][0];
    assert_eq!(change["file"], "x");
    assert_eq!(change["old"]["text"], "keep\nold\n--a\n");
    assert_eq!(change["new"]["text"], "keep\nnew\nmore\n++b|c");
    let write = &items[1];
    assert_eq!(write["action"], "edit");
    assert!(write["added"].is_null() && write["removed"].is_null());
    let change = &detail(&lab, write)["changes"][0];
    assert!(change["old"].is_null());
    assert_eq!(change["new"]["text"], "full");
    assert_eq!(items[2]["action"], "other");
    assert!(detail(&lab, &items[2])["changes"].is_null());
}

#[test]
fn input_edit_keeps_applied_changes_and_falls_back_to_open_on_failure() {
    let lab = start();
    let mut f = file(&lab, "s");
    let call = row(
        "a",
        "",
        json!({"role":"assistant","content":[
            {"type":"toolCall","name":"edit","id":"x","arguments":{"input":"@@:open x\n@@:find\none\n@@:rep\ntwo"}},
            {"type":"toolCall","name":"edit","id":"y","arguments":{"input":"@@:open y\n@@:find\nold\n@@:rep\nnew\n@@:find\nmissing\n@@:rep"}},
            {"type":"toolCall","name":"edit","id":"z","arguments":{"input":"@@:open dir/a b\n@@:find\nmissing\n@@:rep"}},
            {"type":"toolCall","name":"edit","id":"u","arguments":{"input":"unknown"}}
        ]}),
    );
    writeln!(f, "{call}").unwrap();
    for (id, parent, details) in [
        ("x", "a", json!({"path":"/x","diff":"-1|one\n+1|two"})),
        (
            "y",
            "x",
            json!({"path":"/y","diff":"-2|old\n+2|new","rejected":"missing"}),
        ),
        ("z", "y", json!({"diff":"","errorKind":"missing"})),
        ("u", "z", json!({"diff":"","errorKind":"invalid"})),
    ] {
        let result = row(
            id,
            parent,
            json!({"role":"toolResult","toolCallId":id,"isError":id!="x","details":details}),
        );
        writeln!(f, "{result}").unwrap();
    }
    let items = &page(&lab, &[])["items"];
    for (item, path, status, old, new) in [
        (&items[0], "/x", "ok", "one\n", "two"),
        (&items[1], "/y", "failed", "old\n", "new"),
    ] {
        assert_eq!(item["target"], path);
        assert_eq!(item["status"], status);
        assert_eq!(item["added"], 1);
        assert_eq!(item["removed"], 1);
        let change = &detail(&lab, item)["changes"][0];
        assert_eq!(change["file"], path);
        assert_eq!(change["old"]["text"], old);
        assert_eq!(change["new"]["text"], new);
    }
    assert_eq!(items[2]["target"], "dir/a b");
    assert!(items[3]["target"].is_null());
    for item in [&items[2], &items[3]] {
        assert_eq!(item["status"], "failed");
        assert!(item["added"].is_null() && item["removed"].is_null());
        assert!(detail(&lab, item)["changes"].is_null());
    }
}

#[test]
fn input_edits_page_by_file_without_renumbering_other_blocks() {
    let lab = start();
    event(&lab, "s", "before_agent_start");
    let mut f = file(&lab, "s");
    let call = row(
        "a",
        "",
        json!({"role":"assistant","stopReason":"toolUse","content":[
            {"type":"toolCall","name":"edit","id":"x","arguments":{"input":"@@:open a\n@@:find\nA\n@@:rep\nB\n@@:open b\n@@:find\nC\n@@:rep"}},
            {"type":"toolCall","name":"edit","id":"y","arguments":{"input":"@@:open c\n@@:find\nD\n@@:rep\nE\nF\n@@:open d\n@@:find\nG\n@@:rep"}},
            {"type":"text","text":"tail"}
        ]}),
    );
    writeln!(f, "{call}").unwrap();
    let running = page(&lab, &[]);
    for i in 0..2 {
        assert_eq!(running["items"][i]["status"], "running");
    }
    let x = row(
        "b",
        "a",
        json!({"role":"toolResult","toolCallId":"x","isError":false,"details":{
        "diff":"-1|A\n+1|B\n-3|C","perFileResults":[
            {"path":"/a","diff":"-1|A\n+1|B"},{"path":"/b","diff":"-3|C"}
        ]}}),
    );
    let y = row(
        "c",
        "b",
        json!({"role":"toolResult","toolCallId":"y","isError":true,"details":{
        "diff":"-2|D\n+2|E\n+3|F","perFileResults":[
            {"path":"/c","diff":"-2|D\n+2|E\n+3|F"},{"path":"/d","diff":"","rejected":"missing"}
        ]}}),
    );
    writeln!(f, "{x}\n{y}").unwrap();
    let items = &page(&lab, &[])["items"];
    assert_eq!(items.as_array().unwrap().len(), 5);
    assert_eq!(items[0]["id"], running["items"][0]["id"]);
    assert_eq!(items[2]["id"], running["items"][1]["id"]);
    assert_eq!(items[4], running["items"][2]);
    for (item, path, added, old, new) in [
        (&items[0], "/a", 1, "A\n", "B"),
        (&items[1], "/b", 0, "C", ""),
        (&items[2], "/c", 2, "D\n", "E\nF"),
    ] {
        assert_eq!(item["target"], path);
        assert_eq!(item["status"], "ok");
        assert_eq!(item["added"], added);
        assert_eq!(item["removed"], 1);
        let changes = &detail(&lab, item)["changes"];
        assert_eq!(changes.as_array().unwrap().len(), 1);
        assert_eq!(changes[0]["file"], path);
        assert_eq!(changes[0]["old"]["text"], old);
        assert_eq!(changes[0]["new"]["text"], new);
    }
    assert_eq!(items[3]["target"], "/d");
    assert_eq!(items[3]["status"], "failed");
    assert!(items[3]["added"].is_null() && items[3]["removed"].is_null());
    assert!(detail(&lab, &items[3])["changes"].is_null());

    let mut delta = running;
    for i in 0..4 {
        delta = page(
            &lab,
            &["--after", delta["after"].as_str().unwrap(), "--limit", "1"],
        );
        assert_eq!(delta["items"], json!([items[i]]));
        assert_eq!(delta["more"], i < 3);
    }
    assert_eq!(after(&lab, &delta)["items"], json!([]));
    let mut p = page(&lab, &["--limit", "1"]);
    for i in (0..4).rev() {
        p = before(&lab, &p);
        assert_eq!(p["items"], json!([items[i]]));
    }
    assert!(p["before"].is_null());
}

#[test]
fn steering_commands_images_and_incomplete_lines() {
    let lab = start();
    let mut f = file(&lab, "s");
    for entry in [
        row(
            "a",
            "",
            json!({"type":"custom_message","customType":"skill-prompt","display":true,
            "details":{"name":"demo","args":"some args"},"content":"hidden"}),
        ),
        row(
            "b",
            "a",
            json!({"role":"user","steering":true,"content":[{"type":"text","text":"more"},{"type":"image","data":"hidden"}]}),
        ),
        row(
            "c",
            "b",
            json!({"role":"bashExecution","command":"pwd","output":"here","truncated":true}),
        ),
        row(
            "d",
            "c",
            json!({"role":"pythonExecution","code":"1+1","output":"2"}),
        ),
        row(
            "e",
            "d",
            json!({"type":"custom_message","customType":"async-result","display":true}),
        ),
        row("f", "e", json!({"type":"custom_message","display":false})),
        row("g", "f", json!({"type":"branch_summary","summary":""})),
    ] {
        writeln!(f, "{entry}").unwrap();
    }
    write!(f, "bad line\n{}", user("h", "g", "next")).unwrap();
    let p = page(&lab, &[]);
    assert!(!p.to_string().contains("hidden"));
    let items = &p["items"];
    assert_eq!(items.as_array().unwrap().len(), 5);
    assert_eq!(items[0]["source"], "slash");
    assert_eq!(items[0]["text"], "/skill:demo some args");
    assert_eq!(items[1]["kind"], "user");
    assert_eq!(items[1]["images"], 1);
    assert_eq!(items[1]["text"], "more");
    assert_eq!(items[1]["at"], 1704067201.1);
    assert_eq!(items[2]["source"], "shell");
    assert_eq!(items[2]["text"], "pwd");
    assert_eq!(
        detail(&lab, &items[2])["output"],
        json!({"text":"here","truncated":true})
    );
    assert_eq!(items[3]["source"], "shell");
    assert_eq!(items[3]["text"], "1+1");
    assert_eq!(detail(&lab, &items[3])["output"]["text"], "2");
    assert_eq!(items[4]["kind"], "other");
    writeln!(f).unwrap();
    let delta = after(&lab, &p);
    assert_eq!(delta["items"].as_array().unwrap().len(), 1);
    assert_eq!(delta["items"][0]["text"], "next");
}

#[test]
fn interruption_compaction_and_only_unrecovered_errors_after_settlement() {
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
            json!({"role":"assistant","stopReason":"stop","content":[{"type":"text","text":"ok"}]}),
        ),
        row("e", "d", json!({"type":"compaction"})),
        user("f", "e", "again"),
        row(
            "g",
            "f",
            json!({"role":"assistant","stopReason":"error","errorMessage":"first","content":[]}),
        ),
        row(
            "h",
            "g",
            json!({"role":"assistant","stopReason":"error","errorMessage":"final","content":[]}),
        ),
    ] {
        writeln!(f, "{entry}").unwrap();
    }
    let p = page(&lab, &[]);
    let items = &p["items"];
    assert_eq!(items.as_array().unwrap().len(), 5);
    assert_eq!(items[0]["event"], "interrupted");
    assert_eq!(items[2]["text"], "ok");
    assert_eq!(items[3]["event"], "compacted");
    event(&lab, "s", "agent_end");
    let delta = after(&lab, &p);
    assert_eq!(delta["items"].as_array().unwrap().len(), 1);
    assert_eq!(delta["items"][0]["event"], "error");
    assert_eq!(delta["items"][0]["text"], "final");
    assert_eq!(after(&lab, &delta)["items"], json!([]));
}
