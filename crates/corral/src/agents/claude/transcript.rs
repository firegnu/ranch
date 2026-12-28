//! Claude Code's main JSONL conversation. Only a new prompt can rewind
//! history. Sibling assistant blocks and parallel tool results all count.
use super::super::transcript::{Rows, timestamp};
use crate::transcript::{Change, Item, Page};
use serde_json::Value;
use std::{collections::HashMap, fs::File, io};

fn main_row(row: &Value, session: &Value) -> bool {
    row["isSidechain"] != true && (row["sessionId"].is_null() || row["sessionId"] == *session)
}

fn time(row: &Value) -> Option<f64> {
    timestamp(row["timestamp"].as_str()?)
}

fn text(content: &Value) -> Option<String> {
    if let Some(s) = content.as_str() {
        return Some(s.to_owned());
    }
    let parts: Vec<_> = content
        .as_array()?
        .iter()
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str())
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

fn joined(a: Option<&str>, b: Option<&str>) -> Option<String> {
    match (a, b) {
        (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() => Some(format!(
            "{a}{}{b}",
            if a.ends_with('\n') { "" } else { "\n" }
        )),
        (Some(""), Some(b)) | (None, Some(b)) => Some(b.to_owned()),
        (a, _) => a.map(str::to_owned),
    }
}

const OPEN: &str = "<pasted_content id=\"";

fn paste_parts<'a>(prefix: &'a str, rest: &'a str) -> Option<(&'a str, &'a str, &'a str)> {
    let (id, body) = rest.split_once("\">")?;
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return None;
    }
    let (paste, tail) = body.split_once(&format!("</pasted_content id=\"{id}\">"))?;
    // Only the complete envelope owns these five newlines. Keep any extra
    // whitespace and the contents of inline tags verbatim.
    if let (Some(before), Some(text), Some(after)) = (
        prefix.strip_suffix("\n\n"),
        paste.strip_prefix('\n').and_then(|p| p.strip_suffix('\n')),
        tail.strip_prefix('\n'),
    ) {
        return Some((before, text, after));
    }
    Some((prefix, paste, tail))
}

// Never join separate pieces of a draft to manufacture a delivery match.
pub(super) fn whole_paste(s: &str) -> Option<&str> {
    let (prefix, rest) = s.split_once(OPEN)?;
    let (before, text, after) = paste_parts(prefix, rest)?;
    (before.is_empty() && after.is_empty()).then_some(text)
}

fn unpaste(mut s: &str) -> String {
    let mut out = String::new();
    while let Some((prefix, rest)) = s.split_once(OPEN) {
        if let Some((before, text, after)) = paste_parts(prefix, rest) {
            out.push_str(before);
            out.push_str(text);
            s = after;
        } else {
            out.push_str(prefix);
            out.push_str(OPEN);
            s = rest;
        }
    }
    out.push_str(s);
    out
}

fn tag<'a>(s: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    s.strip_prefix(&format!("<{name}>"))?
        .split_once(&format!("</{name}>"))
}
fn wrapped<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let (body, rest) = tag(s, name)?;
    rest.trim().is_empty().then_some(body)
}

enum Command {
    Input(&'static str, String),
    Output(&'static str, String),
}

// Recognize a complete envelope before removing any paste wrappers. A
// transcript quoted in a prompt or pasted into it is still ordinary text.
fn command(s: &str) -> Option<Command> {
    if !s.starts_with('<') {
        return None;
    }
    if let Some(cmd) = wrapped(s, "bash-input") {
        return Some(Command::Input("shell", cmd.to_owned()));
    }
    if let Some((out, tail)) = tag(s, "bash-stdout") {
        let err = if tail.trim().is_empty() {
            ""
        } else {
            wrapped(tail.trim_start(), "bash-stderr")?
        };
        return Some(Command::Output("shell", joined(Some(out), Some(err))?));
    }
    if let Some(out) = wrapped(s, "local-command-stdout") {
        return Some(Command::Output("slash", out.to_owned()));
    }
    let s = tag(s, "command-message").map_or(s, |(_, rest)| rest.trim_start());
    let (name, rest) = tag(s, "command-name")?;
    if name.is_empty() || name.contains(['<', '>']) || name.contains(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim_start();
    let rest = tag(rest, "command-message").map_or(rest, |(_, rest)| rest.trim_start());
    let args = if rest.is_empty() {
        ""
    } else {
        wrapped(rest, "command-args")?
    };
    let mut cmd = format!("/{}", name.trim_start_matches('/'));
    if !args.is_empty() {
        cmd.push(' ');
        cmd.push_str(args);
    }
    Some(Command::Input("slash", cmd))
}

struct ResultBlock {
    end: u64,
    at: f64,
    failed: bool,
    data: Value,
    output: Option<String>,
}

fn counts(data: &Value) -> Option<(usize, usize)> {
    if data["type"] == "create" {
        return Some((data["content"].as_str()?.lines().count(), 0));
    }
    let patch = data["structuredPatch"].as_array()?;
    if patch.is_empty() {
        return None;
    }
    let (mut added, mut removed) = (0, 0);
    for hunk in patch {
        for line in hunk["lines"].as_array()? {
            match line.as_str()?.as_bytes().first() {
                Some(b'+') => added += 1,
                Some(b'-') => removed += 1,
                _ => {}
            }
        }
    }
    Some((added, removed))
}

fn tool<'a>(block: &'a Value, at: f64, running: bool, result: Option<&'a ResultBlock>) -> Item<'a> {
    let name = block["name"].as_str().unwrap_or("");
    let input = &block["input"];
    let action = match name {
        "Read" | "Grep" | "Glob" | "NotebookRead" | "LS" => "read",
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => "edit",
        "Bash" | "PowerShell" => "run",
        "Agent" | "Task" => "agent",
        _ => "other",
    };
    let data = result.map_or(&Value::Null, |r| &r.data);
    let target = ["command", "file_path", "path", "notebook_path"]
        .iter()
        .find_map(|&k| input[k].as_str())
        .or_else(|| data["filePath"].as_str());
    let status = match result {
        Some(r) if r.failed => "failed",
        Some(_) => "ok",
        None if running => "running",
        None => "unknown",
    };
    let mut changes = vec![];
    let mut lines = None;
    if action == "edit" && status == "ok" {
        lines = counts(data);
        if let Some(file) = target {
            let old = data["oldString"]
                .as_str()
                .or_else(|| data["originalFile"].as_str())
                .or_else(|| input["old_string"].as_str());
            let new = data["newString"]
                .as_str()
                .or_else(|| data["content"].as_str())
                .or_else(|| input["new_string"].as_str())
                .or_else(|| input["content"].as_str());
            if old.is_some() || new.is_some() {
                changes.push(Change {
                    file,
                    old,
                    new,
                    truncated: false,
                });
            }
        }
    }
    Item::Tool {
        name,
        action,
        target,
        status,
        seconds: result
            .filter(|r| r.at >= at)
            .map(|r| ((r.at - at) * 1000.).round() / 1000.),
        counts: lines,
        input,
        output: result.and_then(|r| r.output.as_deref()),
        persisted: data["persistedOutputPath"].is_string(),
        changes,
    }
}

fn hidden_user(row: &Value) -> bool {
    row["isMeta"] == true
        || row["isCompactSummary"] == true
        || row["origin"]["kind"] == "task-notification"
}

fn prompt(row: &Value) -> bool {
    row["type"] == "user"
        && !hidden_user(row)
        && !row["message"]["content"]
            .as_array()
            .is_some_and(|blocks| blocks.iter().any(|b| b["type"] == "tool_result"))
}

// Check that the parent exists *and* the jump crosses a prior prompt.
// A missing parent or a jump over sibling results retains the whole run.
fn branch(
    rows: &mut Rows<'_>,
    session: &Value,
    first: &Value,
    parent: &str,
) -> io::Result<Option<(u64, Value)>> {
    let mut skipped = prompt(first);
    while let Some((pos, prior)) = rows.next()? {
        if main_row(&prior, session) {
            if prior["uuid"] == parent {
                return Ok(skipped.then_some((pos, prior)));
            }
            skipped |= prompt(&prior);
        }
    }
    Ok(None)
}

#[derive(Default)]
struct Conversation {
    results: HashMap<String, ResultBlock>,
    outputs: HashMap<&'static str, (u64, String)>,
    closed: Option<u64>,
}

impl Conversation {
    fn active(&self, page: &Page) -> bool {
        self.closed.is_none() && page.active
    }
    fn was_active(&self, page: &Page) -> bool {
        page.was_active && self.closed.is_none_or(|pos| Some(pos) > page.since)
    }

    fn needs_earlier(&self, page: &Page) -> bool {
        let Some(since) = page.since else {
            return true;
        };
        page.needs_before()
            || self.active(page) != self.was_active(page)
            || self.results.values().any(|r| r.end > since)
            || self.outputs.values().any(|(pos, _)| *pos > since)
    }

    fn assistant(&mut self, page: &mut Page, end: u64, at: f64, row: &Value) -> bool {
        let message = &row["message"];
        let content = &message["content"];
        if row["isApiErrorMessage"] == true {
            self.closed = Some(end);
            let reason = text(content);
            return page.push(
                (end, 0),
                at,
                false,
                Item::Event("error", reason.as_deref().or_else(|| row["error"].as_str())),
            );
        }
        if matches!(
            message["stop_reason"].as_str(),
            Some("end_turn" | "stop_sequence")
        ) {
            self.closed = Some(end);
        }
        if let Some(s) = content.as_str() {
            return page.push((end, 0), at, false, Item::Assistant(s));
        }
        let Some(blocks) = content.as_array() else {
            return true;
        };
        for (i, b) in blocks.iter().enumerate().rev() {
            let mut changed = false;
            let result;
            let item = match b["type"].as_str() {
                Some("text") => Item::Assistant(b["text"].as_str().unwrap_or("")),
                Some("thinking" | "redacted_thinking") => Item::Thinking(
                    row["thinkingDurationMs"]
                        .as_f64()
                        .or_else(|| b["thinkingDurationMs"].as_f64())
                        .map(|ms| ms / 1000.),
                ),
                Some("tool_use") => {
                    result = b["id"].as_str().and_then(|id| self.results.remove(id));
                    changed = match &result {
                        Some(r) => Some(r.end) > page.since,
                        None => self.active(page) != self.was_active(page),
                    };
                    tool(b, at, self.active(page), result.as_ref())
                }
                _ => Item::Other,
            };
            if !page.push((end, i), at, changed, item) {
                return false;
            }
        }
        true
    }

    fn results(&mut self, row: &Value, end: u64, at: f64, details: bool) -> bool {
        let Some(blocks) = row["message"]["content"].as_array() else {
            return false;
        };
        let mut any = false;
        for block in blocks.iter().filter(|b| b["type"] == "tool_result") {
            any = true;
            let Some(id) = block["tool_use_id"].as_str() else {
                continue;
            };
            let data = &row["toolUseResult"];
            let failed = block["is_error"] == true
                || data["interrupted"] == true
                || data == "User rejected tool use"
                || row["permissionDecision"] == "deny";
            let output = if details {
                joined(data["stdout"].as_str(), data["stderr"].as_str())
                    .filter(|s| !s.is_empty())
                    .or_else(|| text(&block["content"]))
                    .or_else(|| data.as_str().map(str::to_owned))
            } else {
                None
            };
            self.results.insert(
                id.to_owned(),
                ResultBlock {
                    end,
                    at,
                    failed,
                    data: if details
                        || data["filePath"].is_string()
                        || data["structuredPatch"].is_array()
                        || data["type"] == "create"
                    {
                        data.clone()
                    } else {
                        Value::Null
                    },
                    output,
                },
            );
        }
        any
    }
}

pub(super) fn read(file: &File, snap: &Value, page: &mut Page) -> io::Result<()> {
    let session = &snap["main_session"];
    let mut rows = Rows::new(file, page.size);
    let mut chat = Conversation::default();
    let mut parent: Option<(u64, Option<String>)> = None;
    let mut more = true;
    while more || page.needs_settings(rows.end()) {
        if let Some(since) = page.since
            && rows.end() <= since
            && parent.as_ref().is_none_or(|(prompt, _)| *prompt <= since)
            && !chat.needs_earlier(page)
        {
            break;
        }
        let Some((mut end, mut row)) = rows.next()? else {
            break;
        };
        if !main_row(&row, session) {
            continue;
        }
        if row["uuid"].is_string()
            && let Some((prompt, target)) = parent.take()
        {
            let Some(target) = target else {
                page.rewind(prompt);
                break;
            };
            if row["uuid"] != target {
                let prior = rows.end();
                if let Some(found) = branch(&mut rows, session, &row, &target)? {
                    if page.rewind(prompt) {
                        break;
                    }
                    (end, row) = found;
                } else {
                    rows = Rows::new(file, prior);
                }
            }
        }
        let Some(at) = time(&row) else {
            continue;
        };
        let visible = more && end <= page.end;
        let mut prompt = false;
        let content = match row["type"].as_str() {
            Some("assistant") => {
                let model = &row["message"]["model"];
                if page.needs_settings(end)
                    && row["isApiErrorMessage"] != true
                    && model.is_string()
                    && model != "<synthetic>"
                {
                    page.set_settings(model, &row["effort"]);
                }
                if visible {
                    more = chat.assistant(page, end, at, &row);
                }
                continue;
            }
            Some("system") => match row["subtype"].as_str() {
                Some("compact_boundary") => {
                    if let Some(id) = row["logicalParentUuid"].as_str() {
                        parent = Some((0, Some(id.to_owned())));
                    }
                    if visible {
                        more = page.push((end, 0), at, false, Item::Event("compacted", None));
                    }
                    continue;
                }
                Some("turn_duration") => {
                    if visible {
                        chat.closed = Some(end);
                    }
                    continue;
                }
                Some("local_command") => row.get("content").unwrap_or(&row["message"]["content"]),
                _ => continue,
            },
            Some("attachment") => {
                let a = &row["attachment"];
                if a["type"] != "queued_command" || a["origin"]["kind"] != "human" {
                    continue;
                }
                &a["prompt"]
            }
            Some("user") => {
                if visible && chat.results(&row, end, at, page.details()) {
                    continue;
                }
                if hidden_user(&row) {
                    continue;
                }
                prompt = true;
                &row["message"]["content"]
            }
            _ => continue,
        };
        let images = content.as_array().map_or(0, |blocks| {
            blocks.iter().filter(|b| b["type"] == "image").count()
        });
        let body = text(content);
        if body.is_none() && images == 0 {
            if visible && prompt && content.is_array() {
                more = page.push((end, 0), at, false, Item::Other);
            }
            continue;
        }
        let s = body.as_deref().unwrap_or("");
        if prompt && super::interrupted(s) {
            if visible {
                chat.closed = Some(end);
                more = page.push((end, 0), at, false, Item::Event("interrupted", None));
            }
            continue;
        }
        let command = (row["type"] != "attachment" && images == 0)
            .then(|| command(s))
            .flatten();
        if prompt && !matches!(command, Some(Command::Output(..))) {
            parent = match row.get("parentUuid") {
                Some(Value::Null) => Some((end, None)),
                Some(Value::String(id)) if !id.is_empty() => Some((end, Some(id.clone()))),
                _ => None,
            };
        }
        if !visible {
            continue;
        }
        let pos = (end, 0);
        match command {
            Some(Command::Output(source, out)) => {
                chat.outputs.insert(source, (end, out));
            }
            Some(Command::Input(source, cmd)) => {
                let output = chat.outputs.remove(source);
                let changed = output
                    .as_ref()
                    .is_some_and(|(offset, _)| Some(*offset) > page.since);
                let item = Item::Command {
                    source,
                    text: &unpaste(&cmd),
                    output: output.as_ref().map(|(_, s)| s.as_str()),
                    truncated: false,
                };
                more = page.push(pos, at, changed, item);
            }
            None if row["type"] == "system" => {}
            None => {
                if prompt {
                    chat.closed = Some(end);
                }
                more = page.push(pos, at, false, Item::User(&unpaste(s), images));
            }
        }
    }
    Ok(())
}
