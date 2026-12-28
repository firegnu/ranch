//! canter's public events.jsonl (P2-281). Buffer one turn: its review title
//! and the first of two starts are only known when we reach turn.started.
use super::super::transcript::{Edit, Rows};
use crate::transcript::{Change, Item, Page};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs::File,
    io,
    path::{Path, PathBuf},
};

pub(super) fn locate(dir: &Path, snap: &Value) -> io::Result<Option<PathBuf>> {
    let session: Value =
        serde_json::from_slice(&super::read_public_file(&dir.join("canter-session.json"))?)
            .map_err(io::Error::other)?;
    if session["sessionId"] != snap["main_session"] {
        return Err(io::Error::other(
            "canter sessionId does not match the main session; retry",
        ));
    }
    let path = session["transcriptPath"]
        .as_str()
        .map(Path::new)
        .ok_or_else(|| {
            io::Error::other("missing transcriptPath; reopen canter with a newer version")
        })?;
    if !path.is_absolute() || !path.try_exists()? {
        return Err(io::Error::other("missing canter transcript file"));
    }
    Ok(Some(path.to_owned()))
}

// Fast path for the compact top-level tag. Parse normally if formatting
// differs or the tag might be nested inside an object or array.
fn keep(line: &[u8]) -> bool {
    let Ok(s) = std::str::from_utf8(line) else {
        return false;
    };
    s.strip_prefix('{')
        .and_then(|s| s.split_once(r#""type":"item.delta""#))
        .is_none_or(|(prefix, _)| prefix.contains(['{', '[']))
}

pub(super) fn read(file: &File, snap: &Value, page: &mut Page) -> io::Result<()> {
    let mut rows = Rows::new(file, page.size);
    let mut turn = Vec::new();
    let mut background = HashMap::new();
    let mut skip_to: Option<String> = None;
    let mut more = true;
    while more || page.needs_settings(rows.end()) {
        let since = if turn.is_empty()
            && !page.needs_before()
            && !background.values().any(|(end, _)| Some(*end) > page.since)
        {
            page.since.unwrap_or_default()
        } else {
            0
        };
        let Some((end, row)) = rows.next_matching(since, keep)? else {
            break;
        };
        if row["sessionId"] != snap["main_session"]
            || !row["seq"].is_u64()
            || !row["timestamp"].is_i64()
        {
            continue;
        }
        let Some(kind) = row["type"].as_str() else {
            continue;
        };
        // Settings survive retractions and conversation rewinds.
        if kind == "session.updated" {
            page.settings_record(rows.end(), end);
            if page.needs_settings(end) {
                let settings = &row["settings"];
                page.set_settings(&settings["model"], &settings["reasoningEffort"]);
            }
            continue;
        }
        let rewind = match kind {
            "session.rewound" if row["rewindConversation"] == true => row["beforeTurnId"].as_str(),
            "turn.retracted" => row["turnId"].as_str(),
            _ => None,
        };
        // Even while draining a frozen delta, check newer rows for resets.
        if rewind.is_some() && page.rewind(end) {
            break;
        }
        if !more || end > page.end {
            continue;
        }
        if kind == "backgroundCommand.updated" {
            let command = &row["command"];
            if let Some(id) = command["itemId"].as_str()
                && command["running"].is_boolean()
            {
                background
                    .entry(id.to_owned())
                    .or_insert((end, command.clone()));
            }
            continue;
        }
        if let Some(id) = skip_to.as_deref() {
            if kind == "turn.started" && row["turn"]["id"] == id {
                skip_to = None;
                continue;
            }
            if kind != "session.rewound" || row["record"]["id"] != id {
                continue;
            }
            // The boundary is itself a rewind. Follow its own cut as well.
            skip_to = None;
        }
        if let Some(id) = rewind {
            skip_to = Some(id.to_owned());
            continue;
        }
        match kind {
            "turn.started" if row["turn"]["id"].is_string() => {
                more = show_turn(page, &row["turn"], &turn, &mut background);
                turn.clear();
            }
            "turn.completed" | "item.started" | "item.completed" => turn.push((end, row)),
            _ => {}
        }
    }
    Ok(())
}

struct Step<'a> {
    pos: u64,
    updated: u64,
    start: Option<i64>,
    row: &'a Value,
}

fn show_turn(
    page: &mut Page,
    turn: &Value,
    rows: &[(u64, Value)],
    background: &mut HashMap<String, (u64, Value)>,
) -> bool {
    let mut steps: Vec<Step> = vec![];
    let mut tools = HashMap::new();
    let mut review = None;
    let mut closed = None;
    for &(pos, ref row) in rows.iter().rev() {
        let started = row["type"] == "item.started";
        let start = started.then(|| row["timestamp"].as_i64().unwrap());
        if row["type"] == "turn.completed" {
            if row["turn"]["id"] != turn["id"] {
                continue;
            }
            closed = Some(pos);
        } else {
            let item = &row["item"];
            let Some(id) = item["id"].as_str() else {
                continue;
            };
            if row["turnId"] != turn["id"] {
                continue;
            }
            match item["type"].as_str() {
                Some("userMessage" | "agentMessage" | "reasoning" | "contextCompaction") => {
                    if started {
                        continue;
                    }
                    if item["type"] == "userMessage" && review.is_none() {
                        review = turn["review"].as_str().map(|title| (pos, title));
                    }
                }
                Some(
                    "commandExecution"
                    | "fileRead"
                    | "fileChange"
                    | "webSearch"
                    | "webFetch"
                    | "mcpToolCall"
                    | "collabAgentToolCall"
                    | "plan"
                    | "planProposal"
                    | "userInput"
                    | "backgroundCommandAction"
                    | "mcpToolSearch"
                    | "astGrep",
                ) => {
                    let index = *tools.entry(id).or_insert(steps.len());
                    if let Some(step) = steps.get_mut(index) {
                        step.start = start.or(step.start);
                        step.updated = pos;
                        step.row = row;
                        continue;
                    }
                }
                _ => continue,
            }
        }
        steps.push(Step {
            pos,
            updated: pos,
            start,
            row,
        });
    }
    for step in steps.into_iter().rev() {
        let row = step.row;
        let at = step
            .start
            .unwrap_or_else(|| row["timestamp"].as_i64().unwrap()) as f64
            / 1000.;
        if row["type"] == "turn.completed" {
            let event = match row["turn"]["status"].as_str() {
                Some("interrupted") => Item::Event("interrupted", None),
                Some("failed") => Item::Event("error", row["turn"]["error"]["message"].as_str()),
                _ => continue,
            };
            if !page.push((step.pos, 0), at, false, event) {
                return false;
            }
            continue;
        }
        let item = &row["item"];
        let text;
        let shown = match item["type"].as_str() {
            Some("userMessage") => {
                let mut parts = vec![];
                let mut images = 0;
                for part in item["content"].as_array().into_iter().flatten() {
                    match part["type"].as_str() {
                        Some("text") => parts.extend(part["text"].as_str()),
                        Some("localImage") => images += 1,
                        _ => {}
                    }
                }
                text = parts.join("\n");
                let body = review
                    .filter(|(p, _)| *p == step.pos)
                    .map_or(&*text, |(_, title)| title);
                if body.is_empty() && images == 0 {
                    Item::Other
                } else {
                    Item::User(body, images)
                }
            }
            Some("agentMessage") => {
                if item.get("status").is_some()
                    && !matches!(item["status"].as_str(), Some("completed" | "interrupted"))
                {
                    continue;
                }
                let Some(s) = item["text"].as_str() else {
                    continue;
                };
                Item::Assistant(s)
            }
            Some("reasoning") => Item::Thinking(duration(item)),
            Some("contextCompaction") => {
                if !item["afterTokens"].is_number() {
                    continue;
                }
                Item::Event("compacted", None)
            }
            None => continue,
            Some(kind) => {
                let update = background.remove(item["id"].as_str().unwrap());
                if !step.tool(page, kind, at, closed, update) {
                    return false;
                }
                continue;
            }
        };
        if !page.push((step.pos, 0), at, false, shown) {
            return false;
        }
    }
    true
}

fn duration(item: &Value) -> Option<f64> {
    item["durationMs"]
        .as_f64()
        .filter(|ms| *ms >= 0.)
        .map(|ms| ms / 1000.)
}

fn elapsed(start: Option<i64>, finish: Option<i64>) -> Option<f64> {
    finish?
        .checked_sub(start?)
        .filter(|ms| *ms >= 0)
        .map(|ms| ms as f64 / 1000.)
}

fn truncated(diff: &str) -> bool {
    diff.lines().any(|line| {
        line.strip_prefix("[truncated ")
            .and_then(|s| s.strip_suffix(" bytes]"))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

// Only expose documented arguments, even when a future version adds fields.
fn fields(item: &Value, keys: &[&str]) -> Value {
    let mut object = Value::Null;
    for &key in keys {
        if let Some(value) = item.get(key) {
            object[key] = value.clone();
        }
    }
    object
}

impl Step<'_> {
    fn tool(
        &self,
        page: &mut Page,
        kind: &str,
        at: f64,
        closed: Option<u64>,
        update: Option<(u64, Value)>,
    ) -> bool {
        let item = &self.row["item"];
        let done = self.row["type"] == "item.completed";
        let status = if let Some((_, cmd)) = &update {
            if cmd["running"] == true {
                "running"
            } else {
                match cmd["exitCode"].as_i64() {
                    Some(0) => "ok",
                    Some(_) => "failed",
                    None => "unknown",
                }
            }
        } else if done {
            match item["status"].as_str() {
                Some("completed") => "ok",
                Some("failed" | "declined" | "blocked" | "interrupted") => "failed",
                _ => "unknown",
            }
        } else if closed.is_some() {
            "unknown"
        } else {
            "running"
        };
        let seconds = if let Some((_, cmd)) = &update {
            elapsed(cmd["startedAt"].as_i64(), cmd["completedAt"].as_i64())
        } else if done && self.start.is_some() {
            let duration = if kind == "commandExecution" {
                duration(item)
            } else {
                None
            };
            duration.or_else(|| elapsed(self.start, self.row["timestamp"].as_i64()))
        } else {
            None
        };
        let changed = page.since.is_some_and(|s| {
            self.updated > s
                || match &update {
                    Some((end, _)) => *end > s,
                    None => !done && closed.is_some_and(|c| c > s),
                }
        });
        let output = if done && page.details() {
            item
        } else {
            &Value::Null
        };
        if kind == "commandExecution" && item["source"] == "userShell" {
            return page.push(
                (self.pos, 0),
                at,
                changed,
                Item::Command {
                    source: "shell",
                    text: item["command"].as_str().unwrap_or_default(),
                    output: output["aggregatedOutput"].as_str(),
                    truncated: update.is_some(),
                },
            );
        }
        let files = if kind == "fileChange" {
            item["changes"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
        } else {
            &[]
        };
        // A failed patch can list fewer files than it proposed. Keep one
        // provisional id until the final list is known.
        let count = if done { files.len().max(1) } else { 1 };
        for i in (0..count).rev() {
            let file = files.get(i).unwrap_or(&Value::Null);
            let (action, target) = match kind {
                "commandExecution" => ("run", item["command"].as_str()),
                "fileRead" => ("read", item["path"].as_str()),
                "fileChange" => ("edit", file["path"].as_str()),
                "collabAgentToolCall" => ("agent", None),
                "webSearch" => ("other", item["query"].as_str()),
                "webFetch" => ("other", item["url"].as_str()),
                _ => ("other", None),
            };
            let name = if kind == "mcpToolCall" {
                item["tool"].as_str().unwrap_or(kind)
            } else {
                kind
            };
            let input = if page.details() {
                match kind {
                    "commandExecution" => fields(item, &["command", "cwd"]),
                    "fileRead" => fields(item, &["path", "startLine"]),
                    "fileChange" if file.is_object() => {
                        json!({"path":file["path"],"kind":fields(&file["kind"],&["type","movePath"])})
                    }
                    "collabAgentToolCall" => fields(item, &["tool", "prompt", "agents"]),
                    "webSearch" => fields(item, &["query"]),
                    "webFetch" => fields(item, &["url"]),
                    "mcpToolCall" => item["arguments"].clone(),
                    _ => Value::Null,
                }
            } else {
                Value::Null
            };
            let search;
            let result = match kind {
                "commandExecution" => output["aggregatedOutput"].as_str(),
                "fileRead" => output["content"].as_str(),
                "webFetch" | "mcpToolCall" => output["result"].as_str(),
                "webSearch" => {
                    search = output["results"].as_array().map(|results| {
                        Value::Array(
                            results
                                .iter()
                                .map(|r| fields(r, &["title", "url", "summary", "date"]))
                                .collect(),
                        )
                        .to_string()
                    });
                    output["error"].as_str().or(search.as_deref())
                }
                _ => None,
            };
            let mut edit = Edit::default();
            let mut changes = vec![];
            if status == "ok"
                && let Some(path) = target
                && let Some(diff) = file["diff"].as_str()
            {
                let cut = truncated(diff);
                edit = Edit::unified(diff, page.details());
                if cut {
                    edit.counts = None;
                }
                changes.push(Change {
                    file: path,
                    old: edit.old.as_deref(),
                    new: edit.new.as_deref(),
                    truncated: cut,
                });
            }
            let tool = Item::Tool {
                name,
                action,
                target,
                status,
                seconds,
                counts: edit.counts,
                input: &input,
                output: result,
                persisted: update.is_some(),
                changes,
            };
            if !page.push((self.pos, i), at, changed, tool) {
                return false;
            }
        }
        true
    }
}
