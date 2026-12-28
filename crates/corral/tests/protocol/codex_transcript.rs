use super::{Lab, detail, error, page};
use serde_json::{Value, json};
use std::{fs, io::Write};

fn start(lab: &Lab, name: &str, base: Value) -> fs::File {
    let path = lab.root.path().join("sessions").join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut file = fs::File::create(&path).unwrap();
    let meta =
        json!({"type":"session_meta","payload":{"id":"s","session_id":"s","history_base":base}});
    writeln!(file, "{meta}").unwrap();
    lab.event(
        "SessionStart",
        json!({"cwd":"/tmp","session_id":"s","transcript_path":path}),
    );
    lab.event("UserPromptSubmit", json!({"session_id":"s","prompt":"go"}));
    file
}

fn session() -> (Lab, fs::File) {
    let lab = Lab::new();
    lab.recognized_as("codex");
    let file = start(&lab, "2024/01/01/rollout-a.jsonl", Value::Null);
    (lab, file)
}

fn record(sec: u64, kind: &str, data: Value) -> Value {
    json!({"timestamp":format!("2024-01-01T00:00:{sec:02}.000Z"),"type":kind,"payload":data})
}

fn completed(start: u64, end: u64, mut item: Value) -> Value {
    item["id"] = json!(format!("item-{end}"));
    record(
        end,
        "event_msg",
        json!({"type":"item_completed","item":item,
        "started_at_ms":1704067200000_u64+start*1000,"completed_at_ms":1704067200000_u64+end*1000}),
    )
}

fn call(sec: u64, id: &str, input: &str) -> Value {
    record(
        sec,
        "response_item",
        json!({"type":"custom_tool_call","name":"exec","call_id":id,"input":input}),
    )
}

fn output(sec: u64, id: &str, text: &str) -> Value {
    record(
        sec,
        "response_item",
        json!({"type":"custom_tool_call_output","call_id":id,
        "output":[{"type":"input_text","text":text}]}),
    )
}

fn command(start: u64, end: u64, cmd: &str, status: &str) -> Value {
    completed(
        start,
        end,
        json!({"type":"CommandExecution","command":["/bin/zsh","-lc",cmd],
        "status":status,"aggregated_output":"result"}),
    )
}

fn after(lab: &Lab, p: &Value) -> Value {
    page(lab, &["--after", p["after"].as_str().unwrap()])
}

#[test]
fn current_model_comes_from_the_latest_turn_even_on_older_pages() {
    let (lab, mut file) = session();
    let first = record(1, "turn_context", json!({"model":"first","effort":"low"}));
    writeln!(file, "{first}\n{}\n{}", user(2, "a"), user(3, "b")).unwrap();
    let last = page(&lab, &["--limit", "1"]);
    let next = record(
        4,
        "turn_context",
        json!({"model":"second","effort":"xhigh"}),
    );
    writeln!(file, "{next}\n{}", user(5, "c")).unwrap();
    let older = page(&lab, &["--before", last["before"].as_str().unwrap()]);
    assert_eq!(older["model"], "second");
    assert_eq!(older["effort"], "xhigh");
}

#[test]
fn one_or_more_results_keep_the_call_id_and_split_edits_by_file() {
    let (lab, mut file) = session();
    writeln!(
        file,
        "{}",
        call(
            1,
            "a",
            r#"text(await tools.exec_command({cmd: "echo 'hello'"}))"#
        )
    )
    .unwrap();
    let p = page(&lab, &[]);
    let first = &p["items"][0];
    assert_eq!(first["tool"], "exec");
    assert_eq!(first["status"], "running");
    assert_eq!(first["target"], "echo 'hello'");
    assert_eq!(
        lab.json(&["status", "lab/main"])["supports"]["transcript"],
        true
    );

    writeln!(file, "{}", command(2, 4, "echo 'hello'", "completed")).unwrap();
    let done = after(&lab, &p);
    let run = &done["items"][0];
    assert_eq!(run["id"], first["id"]);
    assert_eq!(run["status"], "ok");
    assert_eq!(run["action"], "run");
    assert_eq!(run["target"], "echo 'hello'");
    assert_eq!(run["seconds"], 2.0);
    assert_eq!(detail(&lab, run)["output"]["text"], "result");
    writeln!(file, "{}", output(5, "a", "wrapper")).unwrap();
    assert_eq!(after(&lab, &done)["items"], json!([]));

    writeln!(file, "{}", call(6, "b", "doWork()")).unwrap();
    let next = after(&lab, &done);
    assert_eq!(next["items"][0]["target"], Value::Null);
    let files = completed(
        7,
        8,
        json!({"type":"FileChange","status":"completed","changes":{
            "a":{"type":"add","content":"one\ntwo\n"},
            "b":{"type":"update","unified_diff":"@@ -1,2 +1,3 @@\n keep\n-old\n+new\n+more\n@@ -9 +10 @@\n---x\n+++x\n","move_path":null}
        }}),
    );
    writeln!(
        file,
        "{files}\n{}\n{}",
        command(9, 10, "check", "failed"),
        output(11, "b", "ok")
    )
    .unwrap();
    let delta = page(
        &lab,
        &["--after", next["after"].as_str().unwrap(), "--limit", "1"],
    );
    assert_eq!(delta["more"], true);
    let a = &delta["items"][0];
    assert_eq!(a["id"], next["items"][0]["id"]);
    assert_eq!(a["action"], "edit");
    assert_eq!(a["target"], "a");
    assert_eq!(a["added"], 2);
    assert_eq!(a["removed"], 0);
    assert_eq!(detail(&lab, a)["changes"][0]["new"]["text"], "one\ntwo\n");
    let rest = after(&lab, &delta);
    assert_eq!(rest["items"].as_array().unwrap().len(), 2);
    let b = &rest["items"][0];
    assert_eq!(b["target"], "b");
    assert_eq!(b["added"], 3);
    assert_eq!(b["removed"], 2);
    let changes = detail(&lab, b)["changes"].clone();
    assert_eq!(changes.as_array().unwrap().len(), 1);
    assert_eq!(changes[0]["file"], "b");
    assert_eq!(changes[0]["old"]["text"], "keep\nold\n--x\n");
    assert_eq!(changes[0]["new"]["text"], "keep\nnew\nmore\n++x\n");
    let last = &rest["items"][1];
    assert_eq!(last["target"], "check");
    assert_eq!(last["status"], "failed");
    assert_eq!(page(&lab, &[])["items"], json!([run, a, b, last]));
}

#[test]
fn bare_output_background_results_and_interrupts_update_only_the_original_tool() {
    let (lab, mut file) = session();
    writeln!(
        file,
        "{}\n{}\n{}\n{}",
        call(1, "a", "start()"),
        output(3, "a", "pending"),
        call(4, "b", "calc()"),
        output(5, "b", "Script failed: invalid")
    )
    .unwrap();
    let p = page(&lab, &[]);
    let items = &p["items"];
    assert_eq!(items.as_array().unwrap().len(), 2);
    assert_eq!(items[0]["status"], "ok");
    assert_eq!(items[1]["status"], "failed");
    assert_eq!(detail(&lab, &items[0])["output"]["text"], "pending");
    writeln!(
        file,
        "{}\n{}",
        call(6, "c", "go()"),
        command(2, 7, "background", "completed")
    )
    .unwrap();
    let delta = after(&lab, &p);
    assert_eq!(delta["items"][0]["id"], items[0]["id"]);
    assert_eq!(delta["items"][0]["target"], "background");
    assert_eq!(delta["items"][1]["status"], "running");
    let id = &delta["items"][1]["id"];
    writeln!(
        file,
        "{}",
        record(8, "event_msg", json!({"type":"turn_aborted"}))
    )
    .unwrap();
    let aborted = after(&lab, &delta);
    assert_eq!(aborted["items"][0]["id"], *id);
    assert_eq!(aborted["items"][0]["status"], "unknown");
    assert_eq!(aborted["items"][1]["event"], "interrupted");
    writeln!(file, "{}", command(7, 9, "stopped", "failed")).unwrap();
    let late = after(&lab, &aborted);
    assert_eq!(late["items"].as_array().unwrap().len(), 1);
    assert_eq!(late["items"][0]["id"], *id);
    assert_eq!(late["items"][0]["status"], "failed");
    assert_eq!(page(&lab, &[])["items"].as_array().unwrap().len(), 4);
}

#[test]
fn messages_shell_and_events_skip_internal_bad_and_partial_records() {
    let (lab, mut file) = session();
    let rows = [
        completed(
            1,
            1,
            json!({"type":"UserMessage","content":[{"type":"text","text":"start"}]}),
        ),
        record(
            2,
            "response_item",
            json!({"type":"message","content":[{"type":"input_text","text":"hidden"}]}),
        ),
        completed(2, 4, json!({"type":"Reasoning","raw_content":["hidden"]})),
        record(
            5,
            "response_item",
            json!({"type":"function_call","name":"send_message_to_user_async","call_id":"msg"}),
        ),
        completed(
            5,
            6,
            json!({"type":"AgentMessage","content":[{"type":"Text","text":"hello"}]}),
        ),
        record(
            7,
            "response_item",
            json!({"type":"function_call_output","call_id":"msg","output":"sent"}),
        ),
        completed(
            8,
            8,
            json!({"type":"UserMessage","content":[{"type":"text","text":"more"},{"type":"local_image","path":"hidden"}]}),
        ),
        completed(
            9,
            10,
            json!({"type":"CommandExecution","source":"user_shell","command":["zsh","-c","pwd"],"aggregated_output":"out"}),
        ),
        completed(11, 12, json!({"type":"ContextCompaction"})),
    ];
    for row in rows {
        writeln!(file, "{row}").unwrap();
    }
    let failure = record(
        13,
        "event_msg",
        json!({"type":"task_complete","error":{"message":"oops"}}),
    );
    write!(file, "not-json\n{failure}").unwrap();
    let p = page(&lab, &[]);
    assert!(!p.to_string().contains("hidden"));
    let items = &p["items"];
    assert_eq!(items.as_array().unwrap().len(), 6);
    assert_eq!(items[0]["text"], "start");
    assert_eq!(items[1]["kind"], "thinking");
    assert_eq!(items[1]["seconds"], 2.0);
    assert_eq!(items[2]["kind"], "assistant");
    assert_eq!(items[2]["text"], "hello");
    assert_eq!(items[3]["kind"], "user");
    assert_eq!(items[3]["text"], "more");
    assert_eq!(items[3]["images"], 1);
    assert_eq!(items[4]["kind"], "command");
    assert_eq!(items[4]["source"], "shell");
    assert_eq!(items[4]["text"], "pwd");
    assert_eq!(detail(&lab, &items[4])["output"]["text"], "out");
    assert_eq!(items[5]["event"], "compacted");
    writeln!(file).unwrap();
    let delta = after(&lab, &p);
    assert_eq!(delta["items"].as_array().unwrap().len(), 1);
    assert_eq!(delta["items"][0]["event"], "error");
    assert_eq!(delta["items"][0]["text"], "oops");
}

fn user(sec: u64, text: &str) -> Value {
    completed(
        sec,
        sec,
        json!({"type":"UserMessage","content":[{"type":"text","text":text}]}),
    )
}

#[test]
fn only_complete_question_replies_show_answers_alone() {
    let (lab, mut file) = session();
    let wrap = |body: &str| {
        format!("<send_user_message_question_reply>\n{body}\n</send_user_message_question_reply>")
    };
    let one = r#"{"answer":"甲","question":"first?","questionItemId":"one"}"#;
    let two = r#"{"answer":"乙","question":"second?","questionItemId":"two"}"#;
    let single = wrap(&format!("[{one}]"));
    let multiple = wrap(&format!("[{one},{two}]"));
    let literal = format!("literal {single}");
    let suffix = format!("{single} literal");
    let bad = wrap("[");
    let invalid = wrap(&format!(
        r#"[{one},{{"answer":"x","question":"?","questionItemId":1}}]"#
    ));
    let texts = [&single, &multiple, &literal, &suffix, &bad, &invalid];
    writeln!(
        file,
        "{}",
        record(
            1,
            "response_item",
            json!({"type":"function_call","name":"request_user_input_async","call_id":"ask"})
        )
    )
    .unwrap();
    for (i, text) in texts.iter().enumerate() {
        writeln!(file, "{}", user(i as u64 + 2, text)).unwrap();
    }
    let p = page(&lab, &[]);
    let shown: Vec<_> = p["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| &v["text"])
        .collect();
    assert_eq!(
        json!(shown),
        json!(["甲", "甲\n乙", literal, suffix, bad, invalid])
    );
}

#[test]
fn two_rewinds_keep_only_each_history_prefix_across_dates() {
    let (lab, mut first) = session();
    writeln!(first, "{}", user(1, "first")).unwrap();
    let base = |file: &fs::File, id: &str, ordinal: u64| {
        json!({"thread_id":id,
        "end_byte_offset":file.metadata().unwrap().len(),"end_ordinal_exclusive":ordinal})
    };
    let a = base(&first, "a", 2);
    writeln!(first, "{}", user(2, "dropped")).unwrap();
    let original = page(&lab, &["--limit", "1"]);
    let mut second = start(&lab, "2024/01/02/rollout-b.jsonl", a);
    writeln!(second, "{}", user(3, "second")).unwrap();
    let b = base(&second, "b", 4);
    writeln!(second, "{}", user(4, "dropped again")).unwrap();
    let middle = after(&lab, &original);
    assert_eq!(middle["reset"], true);
    assert_eq!(middle["items"][0]["text"], "first");
    let mut third = start(&lab, "2024/01/02/rollout-c.jsonl", b);
    let before_prompt = page(&lab, &[]);
    writeln!(third, "{}", user(5, "third")).unwrap();
    let full = after(&lab, &middle);
    assert_eq!(full["reset"], true);
    let items = &full["items"];
    assert_eq!(items.as_array().unwrap().len(), 3);
    let delta = after(&lab, &before_prompt);
    assert_eq!(delta["items"], json!([items[2]]));
    assert!(delta["before"].is_string());
    let mut p = page(
        &lab,
        &[
            "--before",
            original["before"].as_str().unwrap(),
            "--limit",
            "1",
        ],
    );
    assert_eq!(p["reset"], true);
    for (i, text) in ["first", "second", "third"].iter().enumerate().rev() {
        assert_eq!(items[i]["text"], *text);
        assert_eq!(p["items"], json!([items[i]]));
        if i > 0 {
            p = page(
                &lab,
                &["--before", p["before"].as_str().unwrap(), "--limit", "1"],
            );
        }
    }
    assert!(p["before"].is_null());
    detail(&lab, &items[0]);
    error(
        &lab,
        &["--item", original["items"][0]["id"].as_str().unwrap()],
        1,
        "item_not_found",
    );
    let old = lab.root.path().join("sessions/2024/01/01/rollout-a.jsonl");
    fs::rename(&old, old.with_extension("jsonl.zst")).unwrap();
    let short = page(&lab, &[]);
    assert_eq!(short["items"], json!([items[1], items[2]]));
    assert!(short["before"].is_null());
}

#[test]
fn failed_file_change_has_no_applied_lines_or_fragments() {
    let (lab, mut file) = session();
    let failed = completed(
        2,
        3,
        json!({"type":"FileChange","status":"failed",
        "changes":{"a":{"type":"add","content":"proposed\n"}}}),
    );
    writeln!(file, "{}\n{failed}", call(1, "a", "edit()")).unwrap();
    let item = &page(&lab, &[])["items"][0];
    assert_eq!(item["status"], "failed");
    assert!(item["added"].is_null() && item["removed"].is_null());
    assert!(detail(&lab, item)["changes"].is_null());
}
