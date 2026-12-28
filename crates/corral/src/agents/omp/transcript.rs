//! omp keeps background records off the active branch and records tool starts separately.
use super::super::transcript::{
    Edit, timestamp,
    tree::{Branch, Conversation, FileEdit, Format, Tool},
};
use crate::transcript::{Item, Page};
use serde_json::Value;
use std::{collections::HashMap, fs::File, io};

pub(super) fn read(file: &File, _: &Value, page: &mut Page) -> io::Result<()> {
    let mut branch = Branch::new(file, page);
    let mut chat = Conversation::new(Session::default());
    let mut more = true;
    let mut pending = None;
    let mut found_reply = false;
    loop {
        // On a split delta the checkpoint is already at the end of the
        // snapshot. Revisit its results until we reach the last item sent.
        let needed = more && (page.resuming() || pending.is_some() || chat.needs_earlier(page));
        let entry = branch.next(page, needed, "model", |row| row.get("activeLeafId"))?;
        if let Some((end, row)) = &entry {
            let msg = &row["message"];
            if !found_reply
                && page.needs_settings(*end)
                && page.settings.model.is_none()
                && row["type"] == "message"
                && msg["role"] == "assistant"
            {
                found_reply = true;
                page.settings.fallback_model = msg["provider"]
                    .as_str()
                    .zip(msg["model"].as_str())
                    .map(|(provider, model)| format!("{provider}/{model}"));
            }
            if !more || *end > page.end {
                continue;
            }
        }
        // A streamed tool can start just before its assistant message is saved.
        // Hold that message until we've passed the adjacent start records.
        if let Some((_, row)) = &entry
            && row["type"] == "custom"
            && row["customType"] == "tool_execution_start"
        {
            let data = &row["data"];
            if let Some(id) = data["toolCallId"].as_str()
                && let Some(at) = data["startedAt"].as_str().and_then(timestamp)
            {
                chat.format
                    .starts
                    .insert(id.to_owned(), (at * 1000.).round());
            }
            continue;
        }
        if let Some((end, row)) = pending.take() {
            more = chat.visit(page, end, row);
        }
        let Some((end, row)) = entry else { break };
        if !more {
            continue;
        }
        if row["type"] == "message" && row["message"]["role"] == "assistant" {
            pending = Some((end, row));
        } else {
            more = visit(&mut chat, page, end, row);
        }
    }
    Ok(())
}

fn visit(chat: &mut Conversation<Session>, page: &mut Page, end: u64, row: Value) -> bool {
    let Some(at) = row["timestamp"].as_str().and_then(timestamp) else {
        return true;
    };
    let msg = &row["message"];
    let mut command;
    let item = match row["type"].as_str() {
        Some("branch_summary") if row["summary"].as_str().is_none_or(str::is_empty) => return true,
        Some("custom_message")
            if row["customType"] == "skill-prompt" && row["display"] != false =>
        {
            let data = &row["details"];
            let Some(name) = data["name"].as_str() else {
                return true;
            };
            chat.user_turn(end);
            command = format!("/skill:{name}");
            if let Some(args) = data["args"].as_str().filter(|s| !s.is_empty()) {
                command.push(' ');
                command.push_str(args);
            }
            Item::Command {
                source: "slash",
                text: &command,
                output: None,
                truncated: false,
            }
        }
        Some("message") if msg["role"] == "pythonExecution" => Item::Command {
            source: "shell",
            text: msg["code"].as_str().unwrap_or(""),
            output: msg["output"].as_str(),
            truncated: msg["truncated"] == true,
        },
        _ => return chat.visit(page, end, row),
    };
    page.push((end, 0), at, false, item)
}

#[derive(Default)]
struct Session {
    starts: HashMap<String, f64>,
}

fn numbered_diff(diff: &str, details: bool) -> Edit {
    let lines = diff.split_inclusive('\n').filter_map(|line| {
        let (number, body) = line.get(1..)?.split_once('|')?;
        number.parse::<usize>().ok()?;
        Some((line.as_bytes()[0], body))
    });
    Edit::from_lines(lines, details)
}

impl Format for Session {
    fn tool(&mut self, block: &Value, msg: &Value, details: bool) -> Tool {
        let data = &msg["details"];
        let device = block["arguments"]["path"]
            .as_str()
            .is_some_and(|s| s.starts_with("xd://"))
            || !data["xdev"].is_null();
        let action = match block["name"].as_str() {
            Some("bash") => "run",
            Some("read" | "grep" | "glob" | "find") => "read",
            Some("edit" | "write") if !device => "edit",
            _ => "other",
        };
        let seconds = block["id"].as_str().and_then(|id| {
            let start = self.starts.remove(id)?;
            let elapsed = msg["timestamp"].as_f64()? - start;
            (elapsed >= 0.).then_some(elapsed / 1000.)
        });
        let edit = if block["arguments"]["path"].is_string() {
            data["diff"]
                .as_str()
                .map(|diff| numbered_diff(diff, details))
        } else {
            None
        };
        Tool {
            action,
            seconds,
            edit,
            persisted: !data["meta"]["truncation"]["artifactId"].is_null(),
        }
    }

    fn edit_files<'a>(&self, input: &'a Value, msg: &'a Value, details: bool) -> Vec<FileEdit<'a>> {
        let Some(script) = input["input"].as_str() else {
            return vec![];
        };
        let data = &msg["details"];
        if let Some(files) = data["perFileResults"].as_array().filter(|v| !v.is_empty()) {
            return files
                .iter()
                .map(|file| file_edit(file, false, details))
                .collect();
        }
        let mut file = file_edit(data, msg["isError"] == true, details);
        if file.path.is_none() && file.status == "failed" {
            file.path = script
                .lines()
                .find_map(|line| line.strip_prefix("@@:open "))
                .map(str::trim)
                .filter(|s| !s.is_empty());
        }
        vec![file]
    }
}

fn file_edit(file: &Value, failed: bool, details: bool) -> FileEdit<'_> {
    let failed = failed || file["isError"] == true || !file["rejected"].is_null();
    FileEdit {
        path: file["path"].as_str(),
        status: if failed { "failed" } else { "ok" },
        edit: file["diff"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|diff| numbered_diff(diff, details)),
    }
}
