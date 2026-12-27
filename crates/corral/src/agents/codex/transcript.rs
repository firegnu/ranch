//! Read Codex rollouts backwards. Messages come only from completed items.
//! A response call gets a position immediately, even if its work finishes later.
use super::super::transcript::{Rows, timestamp};
use crate::transcript::{Change, Item, Page};
use regex::Regex;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::LazyLock,
};

fn answers(text: &str) -> Option<String> {
    let body = text
        .strip_prefix("<send_user_message_question_reply>\n")?
        .strip_suffix("</send_user_message_question_reply>")?;
    let replies: Vec<Value> = serde_json::from_str(body).ok()?;
    let mut lines = vec![];
    for reply in &replies {
        if reply.as_object()?.len() != 3 {
            return None;
        }
        reply["question"].as_str()?;
        reply["questionItemId"].as_str()?;
        lines.push(reply["answer"].as_str()?);
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

fn text(content: &Value) -> Option<String> {
    if let Some(s) = content.as_str() {
        return Some(s.to_owned());
    }
    let parts: Vec<_> = content
        .as_array()?
        .iter()
        .filter_map(|part| part["text"].as_str())
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

fn command(cmd: &Value) -> Option<String> {
    if let Some(s) = cmd.as_str() {
        return Some(s.to_owned());
    }
    let args = cmd
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<Vec<_>>>()?;
    if let [shell, "-c" | "-lc", script] = args.as_slice()
        && matches!(shell.rsplit('/').next(), Some("zsh" | "bash" | "sh"))
    {
        return Some((*script).to_owned());
    }
    (!args.is_empty()).then(|| args.join(" "))
}

// Only show a literal command. The wrapper is arbitrary JavaScript.
fn literal_command(script: &str) -> Option<String> {
    static CMD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"\bexec_command\s*\(\s*\{\s*"?cmd"?\s*:\s*("(?:[^"\\]|\\.)*"|'[^'\\]*'|`[^`\\]*`)\s*[,}]"#,
        )
        .unwrap()
    });
    let s = CMD.captures(script)?.get(1)?.as_str();
    match s.as_bytes()[0] {
        b'"' => serde_json::from_str(s).ok(),
        b'`' if s.contains("${") => None,
        _ => Some(s[1..s.len() - 1].to_owned()),
    }
}

struct Record {
    end: u64,
    at: i64,
    data: Value,
}

fn seconds(start: i64, end: i64) -> Option<f64> {
    end.checked_sub(start)
        .filter(|&ms| ms >= 0)
        .map(|ms| ms as f64 / 1000.)
}

impl Record {
    fn started(&self) -> i64 {
        self.data["started_at_ms"].as_i64().unwrap_or(self.at)
    }

    fn duration(&self) -> Option<f64> {
        seconds(
            self.data["started_at_ms"].as_i64()?,
            self.data["completed_at_ms"].as_i64()?,
        )
    }

    fn completed(&self, page: &mut Page, pos: u64, changed: bool) -> bool {
        let at = self.started() as f64 / 1000.;
        let item = &self.data["item"];
        let content = &item["content"];
        let message;
        let reply;
        let cmd;
        let kind = item["type"].as_str().unwrap_or("");
        let status = match item["status"].as_str() {
            Some("failed" | "declined" | "rejected" | "cancelled") => "failed",
            _ if item["exit_code"].as_i64().is_some_and(|c| c != 0) || !item["error"].is_null() => {
                "failed"
            }
            _ => "ok",
        };
        let result;
        let shown = match kind {
            "UserMessage" => {
                message = text(content).unwrap_or_default();
                reply = answers(&message);
                let images = content.as_array().map_or(0, |parts| {
                    parts
                        .iter()
                        .filter(|part| {
                            matches!(part["type"].as_str(), Some("image" | "local_image"))
                        })
                        .count()
                });
                Item::User(reply.as_deref().unwrap_or(&message), images)
            }
            "AgentMessage" => {
                message = text(content).unwrap_or_default();
                Item::Assistant(&message)
            }
            "Reasoning" => Item::Thinking(self.duration()),
            "ContextCompaction" => Item::Event("compacted", None),
            "CommandExecution" => {
                cmd = command(&item["command"]);
                let output = item["aggregated_output"].as_str();
                if item["source"] == "user_shell" {
                    Item::Command {
                        source: "shell",
                        text: cmd.as_deref().unwrap_or(""),
                        output,
                    }
                } else {
                    Item::Tool {
                        name: kind,
                        action: "run",
                        target: cmd.as_deref(),
                        status,
                        seconds: self.duration(),
                        counts: None,
                        input: &item["command"],
                        output,
                        persisted: false,
                        changes: vec![],
                    }
                }
            }
            "FileChange" => {
                if let Some(files) = item["changes"].as_object().filter(|m| !m.is_empty()) {
                    for (i, (file, change)) in files.iter().enumerate().rev() {
                        let edit = Edit::parse(change, page.details());
                        let tool = Item::Tool {
                            name: kind,
                            action: "edit",
                            target: Some(file),
                            status,
                            seconds: self.duration(),
                            counts: edit.counts,
                            input: change,
                            output: item["stderr"]
                                .as_str()
                                .filter(|s| !s.is_empty())
                                .or_else(|| item["stdout"].as_str()),
                            persisted: false,
                            changes: vec![Change {
                                file,
                                old: edit.old.as_deref(),
                                new: edit.new.as_deref(),
                            }],
                        };
                        if !page.push((pos, i), at, changed, tool) {
                            return false;
                        }
                    }
                    return true;
                }
                Item::Other
            }
            "McpToolCall" | "ImageView" | "Extension" => {
                let name = item["tool"]
                    .as_str()
                    .or_else(|| item["kind"].as_str())
                    .unwrap_or(kind);
                let (action, target, input) = match kind {
                    "ImageView" => ("read", item["path"].as_str(), &item["path"]),
                    "McpToolCall" => ("other", None, &item["arguments"]),
                    _ => ("other", None, &item["action"]),
                };
                result = if page.details() {
                    text(&item["result"]["content"])
                        .or_else(|| text(&item["error"]["message"]))
                        .or_else(|| text(&item["error"]))
                        .or_else(|| item.get("results").map(Value::to_string))
                } else {
                    None
                };
                Item::Tool {
                    name,
                    action,
                    target,
                    status,
                    seconds: self.duration(),
                    counts: None,
                    input,
                    output: result.as_deref(),
                    persisted: false,
                    changes: vec![],
                }
            }
            _ => Item::Other,
        };
        page.push((pos, 0), at, changed, shown)
    }
}

#[derive(Default)]
struct Edit {
    counts: Option<(usize, usize)>,
    old: Option<String>,
    new: Option<String>,
}

impl Edit {
    fn parse(change: &Value, details: bool) -> Self {
        if let Some(content) = change["content"].as_str() {
            let n = content.lines().count();
            return if change["type"] == "delete" {
                Self {
                    counts: Some((0, n)),
                    old: details.then(|| content.to_owned()),
                    new: None,
                }
            } else {
                Self {
                    counts: Some((n, 0)),
                    old: None,
                    new: details.then(|| content.to_owned()),
                }
            };
        }
        let Some(diff) = change["unified_diff"].as_str() else {
            return Self::default();
        };
        let (mut old, mut new) = (details.then(String::new), details.then(String::new));
        let (mut added, mut removed) = (0, 0);
        // File headers are outside hunks. Inside a hunk even "---" is a removal.
        for line in diff
            .split_inclusive('\n')
            .skip_while(|s| !s.starts_with("@@"))
        {
            let prefix = line.as_bytes()[0];
            match prefix {
                b'+' => added += 1,
                b'-' => removed += 1,
                b' ' => {}
                _ => continue,
            }
            if prefix != b'+'
                && let Some(old) = &mut old
            {
                old.push_str(&line[1..]);
            }
            if prefix != b'-'
                && let Some(new) = &mut new
            {
                new.push_str(&line[1..]);
            }
        }
        Self {
            counts: Some((added, removed)),
            old,
            new,
        }
    }
}

#[derive(Default)]
struct Conversation {
    outputs: HashMap<String, Record>,
    closed: Option<u64>,
    // Rows between a tool completion and its call must wait too, so that
    // standalone completions and subsequent tools stay in their file order.
    pending: BTreeMap<u64, Record>,
    waiting: Vec<(i64, u64)>,
}

impl Conversation {
    fn active(&self, page: &Page) -> bool {
        self.closed.is_none() && page.active
    }

    fn was_active(&self, page: &Page) -> bool {
        page.was_active && self.closed.is_none_or(|pos| Some(pos) > page.since)
    }

    fn needs_earlier(&self, page: &Page, current: bool, end: u64) -> bool {
        let Some(since) = page.since else { return true };
        if !current {
            return page.needs_before();
        }
        end > since
            || page.needs_before()
            || !self.waiting.is_empty()
            || self.active(page) != self.was_active(page)
            || self.outputs.values().any(|out| out.end > since)
    }

    fn call(&mut self, page: &mut Page, row: &Record) -> bool {
        let data = &row.data;
        let output = self.outputs.remove(data["call_id"].as_str().unwrap());
        let name = data["name"].as_str().unwrap_or("");
        let args = data["arguments"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok());
        let input = args
            .as_ref()
            .or_else(|| data.get("arguments"))
            .unwrap_or(&data["input"]);
        let cmd = command(&input["cmd"])
            .or_else(|| command(&input["command"]))
            .or_else(|| literal_command(input.as_str()?));
        let result = output.as_ref().and_then(|out| text(&out.data["output"]));
        let status = if let Some(out) = &output {
            let failed = out.data["status"] == "failed"
                || out.data["is_error"] == true
                || !out.data["output"]["error"].is_null()
                || result.as_deref().is_some_and(|s| {
                    s.starts_with("Script failed")
                        || s.starts_with("aborted by user")
                        || s.starts_with("tool call error")
                });
            if failed { "failed" } else { "ok" }
        } else if self.active(page) {
            "running"
        } else {
            "unknown"
        };
        let changed = match &output {
            Some(out) => Some(out.end) > page.since,
            None => self.active(page) != self.was_active(page),
        };
        let tool = Item::Tool {
            name,
            action: if cmd.is_some() { "run" } else { "other" },
            target: cmd.as_deref(),
            status,
            seconds: output.as_ref().and_then(|out| seconds(row.at, out.at)),
            counts: None,
            input,
            output: result.as_deref(),
            persisted: false,
            changes: vec![],
        };
        page.push((row.end, 0), row.at as f64 / 1000., changed, tool)
    }

    fn flush(&mut self, page: &mut Page) -> bool {
        for (pos, row) in std::mem::take(&mut self.pending).into_iter().rev() {
            let at = row.at as f64 / 1000.;
            let keep = match row.data["type"].as_str() {
                Some("item_completed") => row.completed(page, pos, Some(row.end) > page.since),
                Some("task_started" | "turn_aborted" | "task_complete") => {
                    self.closed = Some(pos);
                    let error = &row.data["error"];
                    if row.data["type"] == "turn_aborted" {
                        page.push((pos, 0), at, false, Item::Event("interrupted", None))
                    } else if !error.is_null() {
                        let reason = error["message"].as_str().or_else(|| error.as_str());
                        page.push((pos, 0), at, false, Item::Event("error", reason))
                    } else {
                        true
                    }
                }
                _ => self.call(page, &row),
            };
            if !keep {
                return false;
            }
        }
        true
    }

    fn visit(&mut self, page: &mut Page, end: u64, mut value: Value) -> bool {
        let Some(at) = value["timestamp"].as_str().and_then(timestamp) else {
            return true;
        };
        let mut row = Record {
            end,
            at: (at * 1000.).round() as i64,
            data: value["payload"].take(),
        };
        let data = &row.data;
        match (value["type"].as_str(), data["type"].as_str()) {
            (Some("response_item"), Some("custom_tool_call_output" | "function_call_output")) => {
                if let Some(id) = data["call_id"].as_str() {
                    self.outputs.insert(id.to_owned(), row);
                }
                return true;
            }
            (Some("response_item"), Some("custom_tool_call" | "function_call")) => {
                let Some(id) = data["call_id"].as_str() else {
                    return true;
                };
                if matches!(
                    data["name"].as_str(),
                    Some("request_user_input_async" | "send_message_to_user_async")
                ) {
                    self.outputs.remove(id);
                    return true;
                }
                // Item ids aren't call ids. Match on start, not finish: commands
                // may complete after the script returns or the turn is aborted.
                let output = self.outputs.get(id);
                let mut first = None;
                self.waiting.retain(|&(start, pos)| {
                    if start < row.at || output.is_some_and(|o| start > o.at) {
                        return true;
                    }
                    first = Some(pos); // reverse scan: last match was written first
                    false
                });
                if let Some(pos) = first {
                    self.outputs.remove(id);
                    row = self.pending.remove(&pos).unwrap();
                }
            }
            (Some("event_msg"), Some("item_completed")) => {
                let item = &data["item"];
                if matches!(
                    item["type"].as_str(),
                    Some(
                        "CommandExecution"
                            | "FileChange"
                            | "McpToolCall"
                            | "ImageView"
                            | "Extension"
                    )
                ) && item["source"] != "user_shell"
                {
                    self.waiting.push((row.started(), end));
                }
            }
            (Some("event_msg"), Some("turn_aborted" | "task_complete")) => {
                self.waiting.retain(|&(start, _)| start <= row.at);
            }
            (Some("event_msg"), Some("task_started")) => {
                self.waiting.retain(|&(start, _)| start < row.at);
            }
            _ => return true,
        }
        self.pending.insert(end, row);
        !self.waiting.is_empty() || self.flush(page)
    }
}

fn read_file(file: &File, end: u64, page: &mut Page, current: bool) -> io::Result<Option<Value>> {
    let mut rows = Rows::new(file, end);
    let mut chat = Conversation::default();
    if !current {
        chat.closed = Some(0);
    }
    let mut base = None;
    loop {
        if !chat.needs_earlier(page, current, rows.end()) {
            return Ok(None);
        }
        let Some((pos, row)) = rows.next()? else {
            break;
        };
        if rows.end() == 0 && row["type"] == "session_meta" {
            base = row["payload"].get("history_base").cloned();
        } else if !chat.visit(page, pos, row) {
            return Ok(None);
        }
    }
    Ok(if chat.flush(page) { base } else { None })
}

fn find(dir: &Path, suffix: &str, depth: usize) -> Option<PathBuf> {
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let Ok(ty) = entry.file_type() else { continue };
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if ty.is_file() && name.ends_with(suffix) {
            return Some(entry.path());
        }
        if depth > 0
            && ty.is_dir()
            && name.bytes().all(|b| b.is_ascii_digit())
            && let Some(path) = find(&entry.path(), suffix, depth - 1)
        {
            return Some(path);
        }
    }
    None
}

fn previous(path: &Path, id: &str, len: u64) -> Option<(File, PathBuf)> {
    let dir = path.parent()?;
    let suffix = format!("{id}.jsonl");
    let path = find(dir, &suffix, 0).or_else(|| {
        let root = dir.ancestors().nth(3)?;
        if root.file_name()? != "sessions" {
            return None;
        }
        find(root, &suffix, 3)
    })?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(&path)
        .ok()?;
    let info = file.metadata().ok()?;
    (info.is_file() && len <= info.len()).then_some((file, path))
}

pub(super) fn read(file: &File, snap: &Value, page: &mut Page) -> io::Result<()> {
    let mut path = PathBuf::from(snap["transcript_path"].as_str().unwrap());
    let mut seen = HashSet::new();
    seen.insert(path.clone());
    let mut base = read_file(file, page.end, page, true)?;
    while let Some(history) = base
        && let Some(id) = history["thread_id"].as_str().filter(|s| !s.is_empty())
        && let Some(len) = history["end_byte_offset"].as_u64()
        && let Some((prior, found)) = previous(&path, id, len)
        && seen.insert(found.clone())
    {
        path = found;
        page.previous_file(len);
        base = read_file(&prior, len, page, false)?;
    }
    Ok(())
}
