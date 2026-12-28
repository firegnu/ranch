use super::Lab;
#[path = "agy_transcript.rs"]
mod agy;
#[path = "canter_transcript.rs"]
mod canter;
#[path = "codex_transcript.rs"]
mod codex;
#[path = "omp_transcript.rs"]
mod omp;
#[path = "pi_transcript.rs"]
mod pi;
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufWriter, Write},
    time::Instant,
};

fn session() -> (Lab, fs::File) {
    let lab = Lab::new();
    lab.recognized();
    let path = lab.root.path().join("session.jsonl");
    let file = fs::File::create(&path).unwrap();
    lab.event(
        "SessionStart",
        json!({"cwd":"/tmp","session_id":"s","transcript_path":path}),
    );
    lab.event("UserPromptSubmit", json!({"session_id":"s","prompt":"go"}));
    (lab, file)
}

fn row(id: &str, parent: &str, kind: &str, content: Value) -> Value {
    json!({"uuid":id,"parentUuid":parent,"type":kind,"sessionId":"s",
        "timestamp":"2024-01-01T00:00:01.100Z","message":{"content":content}})
}

fn page(lab: &Lab, args: &[&str]) -> Value {
    lab.json(&[&["transcript", "lab/main"][..], args].concat())
}
fn detail(lab: &Lab, item: &Value) -> Value {
    let full = page(lab, &["--item", item["id"].as_str().unwrap()]);
    assert_eq!(full["item"], *item);
    full["detail"].clone()
}
fn error(lab: &Lab, args: &[&str], code: i32, kind: &str) {
    let out = lab.out(&[&["transcript", "lab/main"][..], args].concat());
    assert_eq!(out.status.code(), Some(code));
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["error"],
        kind
    );
}

#[test]
fn current_model_uses_the_last_real_claude_reply_and_only_its_effort() {
    let (lab, mut file) = session();
    let mut first = row("a", "", "assistant", json!("first"));
    first["message"]["model"] = json!("first-model");
    first["effort"] = json!("high");
    let mut second = row("b", "a", "assistant", json!("second"));
    second["message"]["model"] = json!("second-model");
    let mut last = row("c", "b", "assistant", json!("placeholder"));
    last["message"]["model"] = json!("<synthetic>");
    writeln!(file, "{first}\n{second}\n{last}").unwrap();
    let p = page(&lab, &["--limit", "1"]);
    assert_eq!(p["model"], "second-model");
    assert_eq!(p.get("effort"), Some(&Value::Null));
}

#[test]
fn parallel_results_replace_running_tools_even_across_pages() {
    let (lab, mut file) = session();
    let mut call = row(
        "a",
        "u",
        "assistant",
        json!([
            {"type":"thinking","thinking":"hidden"},
            {"type":"tool_use","id":"x","name":"Bash","input":{"command":"check"}},
            {"type":"tool_use","id":"y","name":"Read","input":{"file_path":"file"}}
        ]),
    );
    call["thinkingDurationMs"] = json!(2400);
    writeln!(file, "{call}").unwrap();
    let first = page(&lab, &[]);
    let items = &first["items"];
    assert_eq!(items[0]["seconds"], 2.4);
    assert!(!first.to_string().contains("hidden"));
    assert_eq!(items[1]["status"], "running");
    assert_eq!(items[2]["status"], "running");
    assert_ne!(items[1]["id"], items[2]["id"]);
    for (id, tool) in [("r1", "y"), ("r2", "x")] {
        let mut result = row(
            id,
            "a",
            "user",
            json!([{"type":"tool_result","tool_use_id":tool,"is_error":tool=="x","content":"rejected"}]),
        );
        result["timestamp"] = json!("2024-01-01T00:00:03.350Z");
        writeln!(file, "{result}").unwrap();
    }
    let delta = page(
        &lab,
        &["--after", first["after"].as_str().unwrap(), "--limit", "1"],
    );
    assert_eq!(delta["reset"], false);
    assert_eq!(delta["more"], true);
    let failed = &delta["items"][0];
    assert_eq!(failed["id"], items[1]["id"]);
    assert_eq!(failed["status"], "failed");
    assert_eq!(failed["seconds"], 2.25);
    assert_eq!(failed["target"], "check");
    assert_eq!(detail(&lab, failed)["output"]["text"], "rejected");
    let next = page(&lab, &["--after", delta["after"].as_str().unwrap()]);
    assert_eq!(next["more"], false);
    assert_eq!(next["items"][0]["id"], items[2]["id"]);
    assert_eq!(next["items"][0]["status"], "ok");
    assert_eq!(
        page(&lab, &["--after", next["after"].as_str().unwrap()])["items"],
        json!([])
    );
    assert_eq!(
        page(&lab, &[])["items"],
        json!([items[0], failed, next["items"][0]])
    );
    // Following one parallel result does not retract its sibling.
    writeln!(file, "{}", row("q", "r1", "user", json!("continue"))).unwrap();
    let continued = page(&lab, &["--after", next["after"].as_str().unwrap()]);
    assert_eq!(continued["reset"], false);
    assert_eq!(continued["items"].as_array().unwrap().len(), 1);
    assert_eq!(page(&lab, &[])["items"][1], *failed);
}

#[test]
fn rewind_discards_abandoned_branch_but_pagination_crosses_compaction() {
    let (lab, mut file) = session();
    writeln!(file, "{}", row("u", "", "user", json!("kept"))).unwrap();
    writeln!(
        file,
        "{}",
        json!({"type":"system","subtype":"compact_boundary","parentUuid":null,
        "logicalParentUuid":"u","uuid":"c","sessionId":"s","timestamp":"2024-01-01T00:00:02.000Z"})
    )
    .unwrap();
    let mut summary = row("s", "c", "user", json!("summary"));
    summary["isCompactSummary"] = json!(true);
    writeln!(file, "{summary}").unwrap();
    writeln!(file, "{}", row("p", "s", "user", json!("old"))).unwrap();
    writeln!(
        file,
        "{}",
        row(
            "a",
            "p",
            "assistant",
            json!([{"type":"text","text":"old reply"}])
        )
    )
    .unwrap();
    let last = page(&lab, &["--limit", "2"]);
    let before = last["before"].as_str().unwrap();
    let earlier = page(&lab, &["--before", before]);
    assert_eq!(earlier["items"][0]["text"], "kept");
    assert_eq!(earlier["items"][1]["event"], "compacted");
    assert_eq!(earlier["before"], Value::Null);
    writeln!(file, "{}", row("new", "s", "user", json!("replacement"))).unwrap();
    for args in [
        &["--after", last["after"].as_str().unwrap()][..],
        &["--before", before],
        &[],
    ] {
        let current = page(&lab, args);
        assert_eq!(current["reset"], !args.is_empty());
        assert_eq!(current["items"].as_array().unwrap().len(), 3);
        assert_eq!(current["items"][2]["text"], "replacement");
        assert_eq!(current["items"][0], earlier["items"][0]);
    }
    error(
        &lab,
        &["--item", last["items"][0]["id"].as_str().unwrap()],
        1,
        "item_not_found",
    );
    let tail = page(&lab, &["--limit", "1"]);
    let other = lab.root.path().join("other.jsonl");
    fs::write(&other, "").unwrap();
    lab.event(
        "SessionStart",
        json!({"cwd":"/tmp","session_id":"next","transcript_path":other}),
    );
    for key in ["before", "after"] {
        let changed = page(&lab, &[&format!("--{key}"), tail[key].as_str().unwrap()]);
        assert_eq!(changed["reset"], true);
        assert_eq!(changed["session"], "next");
        assert_eq!(changed["items"], json!([]));
    }
}

#[test]
fn claude_paste_removes_only_the_wrappers_own_newlines() {
    let (lab, mut file) = session();
    let text = "\n甲  \n\n乙\n";
    let paste = super::pasted(text);
    let prompt = format!("前\n\n{paste}\n\n后");
    writeln!(file, "{}", row("u", "", "user", json!(prompt))).unwrap();
    assert_eq!(
        page(&lab, &[])["items"][0]["text"],
        format!("前\n\n{text}\n\n后")
    );
}

#[test]
fn human_input_paste_and_commands_keep_literal_tags_and_pair_late_output() {
    let (lab, mut file) = session();
    let literal = "<bash-input>cmd</bash-input> 是标签，<pasted_content id=\"1\"> 也是";
    let pasted = format!("开头<pasted_content id=\"12\">{literal}</pasted_content id=\"12\">结尾");
    writeln!(
        file,
        "{}",
        row(
            "u",
            "",
            "user",
            json!([{"type":"text","text":pasted},{"type":"image","source":{"data":"hidden"}}])
        )
    )
    .unwrap();
    for origin in ["human", "task-notification"] {
        let mut queued = row(origin, "u", "attachment", Value::Null);
        queued["attachment"] =
            json!({"type":"queued_command","origin":{"kind":origin},"prompt":literal});
        writeln!(file, "{queued}").unwrap();
    }
    let mut meta = row("m", "human", "user", json!("hidden"));
    meta["isMeta"] = json!(true);
    writeln!(file, "{meta}").unwrap();
    writeln!(
        file,
        "{}",
        row(
            "b",
            "m",
            "user",
            json!("<bash-input>git status</bash-input>")
        )
    )
    .unwrap();
    let last = page(&lab, &[]);
    let items = last["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["text"], format!("开头{literal}结尾"));
    assert_eq!(items[0]["images"], 1);
    assert_eq!(items[1]["text"], literal);
    assert_eq!(items[2]["source"], "shell");
    assert_eq!(items[2]["text"], "git status");
    assert_eq!(detail(&lab, &items[2])["output"], Value::Null);
    writeln!(
        file,
        "{}",
        row(
            "o",
            "b",
            "user",
            json!("<bash-stdout>clean</bash-stdout><bash-stderr></bash-stderr>")
        )
    )
    .unwrap();
    let mut slash = row("l", "o", "system", Value::Null);
    slash["subtype"] = json!("local_command");
    slash["content"] = json!(
        "<command-name>/model</command-name>\n<command-message>model</command-message>\n<command-args>test</command-args>"
    );
    writeln!(file, "{slash}").unwrap();
    writeln!(
        file,
        "{}",
        row(
            "z",
            "l",
            "user",
            json!("<local-command-stdout>set</local-command-stdout>")
        )
    )
    .unwrap();
    writeln!(
        file,
        "{}",
        row(
            "n",
            "z",
            "user",
            json!("<command-name>/help</command-name><command-args></command-args>")
        )
    )
    .unwrap();
    let next = page(&lab, &["--after", last["after"].as_str().unwrap()]);
    let delta = next["items"].as_array().unwrap();
    assert_eq!(delta.len(), 3);
    assert_eq!(delta[0], items[2]);
    assert_eq!(detail(&lab, &delta[0])["output"]["text"], "clean");
    assert_eq!(delta[1]["source"], "slash");
    assert_eq!(delta[1]["text"], "/model test");
    assert_eq!(detail(&lab, &delta[1])["output"]["text"], "set");
    assert_eq!(delta[2]["text"], "/help");
}

#[test]
fn edits_new_files_and_unfinished_tools() {
    let (lab, mut file) = session();
    for (name, res) in [
        (
            "Edit",
            json!({"filePath":"a","oldString":"old","newString":"new\nmore",
            "structuredPatch":[{"lines":[" context","-old","+new"]},{"lines":["+more"]}]}),
        ),
        (
            "Write",
            json!({"type":"create","filePath":"b","originalFile":null,"content":"one\ntwo\n","structuredPatch":[]}),
        ),
        ("Agent", Value::Null),
    ] {
        writeln!(file,"{}",row(name,"","assistant",json!([{"type":"tool_use","id":name,"name":name,"input":{"file_path":res["filePath"]}}]))).unwrap();
        if !res.is_null() {
            let mut result = row(
                &format!("r{name}"),
                name,
                "user",
                json!([{"type":"tool_result","tool_use_id":name}]),
            );
            result["toolUseResult"] = res;
            writeln!(file, "{result}").unwrap();
        }
    }
    let p = page(&lab, &[]);
    let items = &p["items"];
    assert_eq!(items[0]["added"], 2);
    assert_eq!(items[0]["removed"], 1);
    assert_eq!(items[1]["added"], 2);
    assert_eq!(items[1]["removed"], 0);
    assert_eq!(detail(&lab, &items[0])["changes"][0]["old"]["text"], "old");
    assert_eq!(
        detail(&lab, &items[1])["changes"][0]["new"]["text"],
        "one\ntwo\n"
    );
    assert_eq!(items[2]["status"], "running");
    lab.event("Stop", json!({"session_id":"s"}));
    let ended = page(&lab, &["--after", p["after"].as_str().unwrap()]);
    assert_eq!(ended["items"].as_array().unwrap().len(), 1);
    assert_eq!(ended["items"][0]["id"], items[2]["id"]);
    assert_eq!(ended["items"][0]["status"], "unknown");
}

#[test]
fn half_line_bad_rows_and_unicode_limits() {
    let (lab, mut file) = session();
    let text = "界".repeat(90000);
    let assistant = row(
        "reply",
        "u",
        "assistant",
        json!([{"type":"text","text":text}]),
    );
    writeln!(file, "{}", row("u", "", "user", json!("hi"))).unwrap();
    writeln!(file, "not-json\n{{\"type\":\"unknown\"}}").unwrap();
    write!(file, "{assistant}").unwrap();
    let p = page(&lab, &[]);
    assert_eq!(p["items"].as_array().unwrap().len(), 1);
    writeln!(file).unwrap();
    let next = page(&lab, &["--after", p["after"].as_str().unwrap()]);
    let msg = &next["items"][0];
    assert!(next["before"].is_string());
    assert_eq!(
        page(&lab, &["--before", next["before"].as_str().unwrap()])["items"],
        p["items"]
    );
    assert_eq!(msg["truncated"], true);
    assert_eq!(msg["text"].as_str().unwrap().len(), 65535);
    let d = detail(&lab, msg);
    assert_eq!(d["text"]["text"].as_str().unwrap().len(), 262143);
    assert_eq!(d["text"]["truncated"], true);
    for i in 0..35 {
        writeln!(
            file,
            "{}",
            row(
                &i.to_string(),
                "",
                "assistant",
                json!([{"type":"text","text":&text[..65535]}])
            )
        )
        .unwrap();
    }
    let large = page(&lab, &["--after", next["after"].as_str().unwrap()]);
    assert!(large.to_string().len() <= 2 * 1024 * 1024);
    assert_eq!(large["more"], true);
    let rest = page(&lab, &["--after", large["after"].as_str().unwrap()]);
    assert_eq!(
        large["items"].as_array().unwrap().len() + rest["items"].as_array().unwrap().len(),
        35
    );
    assert_eq!(rest["more"], false);
    // JSON escaping can overflow a reply even when both sides of the edit
    // fit the per-string byte limit.
    let edit = row(
        "e",
        "34",
        "assistant",
        json!([{
            "type":"tool_use","name":"Edit","id":"edit","input":{"file_path":"界".repeat(1400)}
        }]),
    );
    let mut result = row(
        "r",
        "e",
        "user",
        json!([{"type":"tool_result","tool_use_id":"edit"}]),
    );
    let control = "\u{1}".repeat(220_000);
    result["toolUseResult"] = json!({"oldString":control,"newString":control});
    writeln!(file, "{edit}\n{result}").unwrap();
    let edit = page(&lab, &["--limit", "1"]);
    let tool = &edit["items"][0];
    assert_eq!(tool["target"].as_str().unwrap().len(), 4095);
    assert_eq!(tool["truncated"], true);
    let full = page(&lab, &["--item", tool["id"].as_str().unwrap()]);
    assert!(full.to_string().len() <= 2 * 1024 * 1024);
    assert_eq!(full["detail"]["changes"][0]["new"]["truncated"], true);
    file.set_len(0).unwrap();
    assert_eq!(
        page(&lab, &["--after", rest["after"].as_str().unwrap()])["reset"],
        true
    );
}

#[test]
fn support_and_empty_session() {
    let lab = Lab::new();
    lab.recognized();
    let st = lab.json(&["status", "lab/main"]);
    assert_eq!(st["capabilities"]["answer"], 1);
    assert_eq!(
        st["supports"],
        json!({"transcript":true,"answer":false,"steer":true})
    );
    let empty = page(&lab, &[]);
    assert_eq!(empty["session"], Value::Null);
    assert_eq!(empty["items"], json!([]));
    error(&lab, &["--after", "bad"], 1, "usage");
    error(&lab, &["--item", "id", "--limit", "1"], 1, "usage");
    lab.event(
        "SessionStart",
        json!({"cwd":"/tmp","session_id":"s","transcript_path":lab.root.path().join("missing")}),
    );
    error(&lab, &[], 1, "transcript_unreadable");
    lab.json(&["stop", "lab/main"]);
    lab.json(&["start", "lab/main", "--", "/bin/cat"]);
    error(&lab, &[], 9, "unsupported");
}

#[test]
#[ignore = "release timing on a synthetic 150 MiB session"]
fn large_session() {
    let (lab, file) = session();
    let mut file = BufWriter::new(file);
    let padding = json!({"type":"progress","data":"x".repeat(40*1024)}).to_string();
    for i in 0u32..3840 {
        writeln!(file, "{padding}").unwrap();
        writeln!(
            file,
            "{}",
            row(
                &i.to_string(),
                &i.wrapping_sub(1).to_string(),
                "user",
                json!("hi")
            )
        )
        .unwrap();
    }
    file.flush().unwrap();
    let start = Instant::now();
    let last = page(&lab, &[]);
    let tail = start.elapsed();
    assert_eq!(last["items"].as_array().unwrap().len(), 50);
    writeln!(file, "{}", row("a", "3839", "user", json!("hi"))).unwrap();
    file.flush().unwrap();
    let start = Instant::now();
    let delta = page(&lab, &["--after", last["after"].as_str().unwrap()]);
    eprintln!(
        "{} bytes, last page {tail:?}, after {:?}",
        file.get_ref().metadata().unwrap().len(),
        start.elapsed()
    );
    assert_eq!(delta["items"].as_array().unwrap().len(), 1);
    assert_eq!(delta["reset"], false);
}
