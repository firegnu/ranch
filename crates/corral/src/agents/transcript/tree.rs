//! Sessions stored as a tree of messages linked by parentId.
use super::{Edit, Rows, timestamp};
use crate::transcript::{Change, Item, Page};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

fn find(root: &Path, session: &str) -> io::Result<Option<PathBuf>> {
    let dirs = match fs::read_dir(root) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    // The timestamp has no underscores. A custom session id can have them.
    let filename = format!("{session}.jsonl");
    for dir in dirs {
        let dir = dir?;
        if !dir.file_type()?.is_dir() {
            continue;
        }
        for entry in fs::read_dir(dir.path())? {
            let entry = entry?;
            if let Some((_, name)) = entry.file_name().to_str().and_then(|s| s.split_once('_'))
                && name == filename
                && entry.file_type()?.is_file()
            {
                return Ok(Some(entry.path()));
            }
        }
    }
    Ok(None)
}

pub fn locate(
    dir: &Path,
    snap: &Value,
    root: &str,
    settled: impl Fn(&Value) -> bool,
) -> io::Result<Option<PathBuf>> {
    let home = std::env::var_os("HOME").ok_or_else(|| io::Error::other("missing HOME"))?;
    let session = snap["main_session"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| io::Error::other("missing session id"))?;
    let root = PathBuf::from(home).join(root);
    if let Some(path) = find(&root, session)? {
        return Ok(Some(path));
    }

    super::missing_file(dir, snap, settled)
}

pub struct Branch<'a> {
    rows: Rows<'a>,
    parent: Option<(u64, Option<String>)>,
    found_model: bool,
    found_effort: bool,
}

impl<'a> Branch<'a> {
    pub fn new(file: &'a File, page: &Page) -> Self {
        Self {
            rows: Rows::new(file, page.size),
            parent: None,
            found_model: false,
            found_effort: false,
        }
    }

    pub fn next(
        &mut self,
        page: &mut Page,
        more: bool,
        model_field: &str,
        active_leaf: fn(&Value) -> Option<&Value>,
    ) -> io::Result<Option<(u64, Value)>> {
        // Even after filling the page, check links added since its cursor.
        while more
            || (!(self.found_model && self.found_effort) && page.needs_settings(self.rows.end()))
            || page.checkpoint.is_some_and(|c| {
                self.rows.end() > c || self.parent.as_ref().is_some_and(|(end, _)| *end > c)
            })
        {
            let Some((end, row)) = self.rows.next()? else {
                break;
            };
            if row["type"] == "session"
                || !row["id"].is_string()
                || !matches!(row.get("parentId"), Some(Value::String(_) | Value::Null))
            {
                continue;
            }
            if let Some(leaf) = active_leaf(&row) {
                if self.parent.is_none() {
                    self.parent = Some((end, leaf.as_str().map(str::to_owned)));
                }
                continue;
            }
            if let Some((child, id)) = &self.parent
                && id.as_ref().is_none_or(|id| row["id"] != *id)
            {
                if page.rewind(*child) || id.is_none() {
                    break;
                }
                continue;
            }
            self.parent = Some((end, row["parentId"].as_str().map(str::to_owned)));
            if page.needs_settings(end) {
                let kind = row["type"].as_str();
                if matches!(kind, Some("model_change" | "thinking_level_change")) {
                    page.settings_record(self.rows.end(), end);
                }
                match kind {
                    Some("model_change") if !self.found_model => {
                        page.settings.model = row[model_field].as_str().map(str::to_owned);
                        page.settings.fallback_model = None;
                        self.found_model = true;
                    }
                    Some("thinking_level_change") if !self.found_effort => {
                        page.settings.effort = row["thinkingLevel"].as_str().map(str::to_owned);
                        self.found_effort = true;
                    }
                    _ => {}
                }
            }
            return Ok(Some((end, row)));
        }
        Ok(None)
    }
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

pub struct Tool {
    pub action: &'static str,
    pub seconds: Option<f64>,
    pub persisted: bool,
    pub edit: Option<Edit>,
}

pub struct FileEdit<'a> {
    pub path: Option<&'a str>,
    pub status: &'static str,
    pub edit: Option<Edit>,
}

pub trait Format {
    fn tool(&mut self, block: &Value, msg: &Value, details: bool) -> Tool;
    fn edit_files<'a>(
        &self,
        _input: &'a Value,
        _msg: &'a Value,
        _details: bool,
    ) -> Vec<FileEdit<'a>> {
        vec![]
    }
    fn skill(&self, _text: &str) -> Option<String> {
        None
    }
}

pub struct Conversation<F> {
    pub format: F,
    results: HashMap<String, (u64, Value)>,
    closed: Option<u64>,
    later_assistant: bool,
}

impl<F: Format> Conversation<F> {
    pub fn new(format: F) -> Self {
        Self {
            format,
            results: HashMap::new(),
            closed: None,
            later_assistant: false,
        }
    }

    pub fn user_turn(&mut self, end: u64) {
        self.closed = Some(end);
        self.later_assistant = false;
    }

    fn active(&self, page: &Page) -> bool {
        self.closed.is_none() && page.active
    }

    fn was_active(&self, page: &Page) -> bool {
        page.was_active && self.closed.is_none_or(|end| Some(end) > page.since)
    }

    pub fn needs_earlier(&self, page: &Page) -> bool {
        let Some(since) = page.since else { return true };
        page.needs_before()
            || self.active(page) != self.was_active(page)
            || self.results.values().any(|(end, _)| *end > since)
    }

    pub fn visit(&mut self, page: &mut Page, end: u64, mut row: Value) -> bool {
        let Some(at) = row["timestamp"].as_str().and_then(timestamp) else {
            return true;
        };
        let body;
        let command;
        let item = match row["type"].as_str() {
            Some("compaction") => Item::Event("compacted", None),
            Some("branch_summary") => Item::Other,
            Some("custom_message") if row["display"] == true => Item::Other,
            Some("message") => {
                let msg = &row["message"];
                let content = &msg["content"];
                match msg["role"].as_str() {
                    Some("user") => {
                        self.user_turn(end);
                        let images = content.as_array().map_or(0, |blocks| {
                            blocks.iter().filter(|b| b["type"] == "image").count()
                        });
                        body = text(content).unwrap_or_default();
                        if images == 0
                            && let Some(cmd) = self.format.skill(&body)
                        {
                            command = cmd;
                            Item::Command {
                                source: "slash",
                                text: &command,
                                output: None,
                                truncated: false,
                            }
                        } else {
                            Item::User(&body, images)
                        }
                    }
                    Some("bashExecution") => Item::Command {
                        source: "shell",
                        text: msg["command"].as_str().unwrap_or(""),
                        output: msg["output"].as_str(),
                        truncated: msg["truncated"] == true || msg["fullOutputPath"].is_string(),
                    },
                    Some("toolResult") => {
                        if let Some(id) = msg["toolCallId"].as_str() {
                            self.results
                                .insert(id.to_owned(), (end, row["message"].take()));
                        }
                        return true;
                    }
                    Some("assistant") => return self.assistant(page, end, at, msg),
                    _ => return true,
                }
            }
            _ => return true,
        };
        page.push((end, 0), at, false, item)
    }

    fn assistant(&mut self, page: &mut Page, end: u64, at: f64, msg: &Value) -> bool {
        let blocks = msg["content"].as_array().map_or(&[][..], Vec::as_slice);
        let reason = msg["stopReason"].as_str();
        // Retry attempts precede the next assistant message in the same turn.
        // The final error can become visible on settlement without a file append.
        let event = match reason {
            Some("aborted") => Some(Item::Event("interrupted", None)),
            Some("error") if !self.later_assistant && !self.active(page) => {
                Some(Item::Event("error", msg["errorMessage"].as_str()))
            }
            _ => None,
        };
        if let Some(item) = event
            && !page.push(
                (end, blocks.len()),
                at,
                reason == Some("error") && self.was_active(page),
                item,
            )
        {
            return false;
        }
        self.later_assistant = true;
        // An error alone doesn't close the turn. It may already have been
        // present when a prior poll still saw unresolved calls as running.
        if matches!(reason, Some("stop" | "length" | "aborted")) {
            self.closed = Some(end);
        }
        for (i, block) in blocks.iter().enumerate().rev() {
            let pos = (end, i);
            let more = match block["type"].as_str() {
                Some("thinking") => page.push(pos, at, false, Item::Thinking(None)),
                Some("text") => page.push(
                    pos,
                    at,
                    false,
                    Item::Assistant(block["text"].as_str().unwrap_or("")),
                ),
                Some("toolCall") => self.tool(page, pos, at, block),
                _ => page.push(pos, at, false, Item::Other),
            };
            if !more {
                return false;
            }
        }
        true
    }

    fn tool(&mut self, page: &mut Page, pos: (u64, usize), at: f64, block: &Value) -> bool {
        let name = block["name"].as_str().unwrap_or("");
        let input = &block["arguments"];
        let target = input["command"].as_str().or_else(|| input["path"].as_str());
        let result = block["id"].as_str().and_then(|id| self.results.remove(id));
        let changed = match &result {
            Some((end, _)) => Some(*end) > page.since,
            None => self.active(page) != self.was_active(page),
        };
        let status = match &result {
            Some((_, msg)) if msg["isError"] == true => "failed",
            Some(_) => "ok",
            None if self.active(page) => "running",
            None => "unknown",
        };
        let msg = result.as_ref().map_or(&Value::Null, |(_, msg)| msg);
        let tool = self.format.tool(block, msg, page.details());
        let output = page.details().then(|| text(&msg["content"])).flatten();
        let files =
            if name == "edit" && tool.action == "edit" && target.is_none() && result.is_some() {
                self.format.edit_files(input, msg, page.details())
            } else {
                vec![]
            };
        let single = FileEdit {
            path: target,
            status,
            edit: tool.edit.filter(|_| status == "ok"),
        };
        let parts = if files.is_empty() {
            std::slice::from_ref(&single)
        } else {
            &files
        };
        for (i, part) in parts.iter().enumerate().rev() {
            let mut changes = vec![];
            let mut counts = None;
            if tool.action == "edit"
                && let Some(file) = part.path
            {
                if name == "edit"
                    && let Some(edit) = &part.edit
                {
                    counts = edit.counts;
                    changes.push(Change {
                        truncated: false,
                        file,
                        old: edit.old.as_deref(),
                        new: edit.new.as_deref(),
                    });
                } else if name == "write" && part.status == "ok" {
                    changes.push(Change {
                        truncated: false,
                        file,
                        old: None,
                        new: input["content"].as_str(),
                    });
                }
            }
            if !page.push_part(
                pos,
                i,
                at,
                changed,
                Item::Tool {
                    name,
                    action: tool.action,
                    target: part.path,
                    status: part.status,
                    seconds: tool.seconds,
                    counts,
                    input,
                    output: output.as_deref(),
                    persisted: tool.persisted,
                    changes,
                },
            ) {
                return false;
            }
        }
        true
    }
}
