//! pi sessions are trees. Only entries on the last leaf's path form the conversation.
use super::super::transcript::{
    Edit,
    tree::{self, Branch, Conversation, Format, Tool},
};
use crate::transcript::Page;
use regex::Regex;
use serde_json::Value;
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::LazyLock,
};

pub(super) fn locate(dir: &Path, snap: &Value) -> io::Result<Option<PathBuf>> {
    tree::locate(dir, snap, ".pi/agent/sessions", |e| {
        e["ev"] == "agent_settled"
    })
}

pub(super) fn read(file: &File, _: &Value, page: &mut Page) -> io::Result<()> {
    let mut branch = Branch::new(file, page);
    let mut chat = Conversation::new(Session);
    let mut more = true;
    while let Some((end, row)) =
        branch.next(page, more && chat.needs_earlier(page), "modelId", |_| None)?
    {
        if more && end <= page.end {
            more = chat.visit(page, end, row);
        }
    }
    Ok(())
}

struct Session;

impl Format for Session {
    fn tool(&mut self, block: &Value, msg: &Value, details: bool) -> Tool {
        let action = match block["name"].as_str() {
            Some("bash") => "run",
            Some("read" | "grep" | "find" | "ls") => "read",
            Some("edit" | "write") => "edit",
            _ => "other",
        };
        let data = &msg["details"];
        Tool {
            action,
            seconds: msg["durationMs"].as_f64().map(|ms| ms / 1000.),
            persisted: data["fullOutputPath"].is_string(),
            edit: data["patch"]
                .as_str()
                .map(|patch| Edit::unified(patch, details)),
        }
    }

    fn skill(&self, text: &str) -> Option<String> {
        static SKILL: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r#"(?s)^<skill name="([^"]+)" location="[^"]+">\n.*?\n</skill>(?:\n\n(.+))?$"#,
            )
            .unwrap()
        });
        let caps = SKILL.captures(text)?;
        let mut cmd = format!("/skill:{}", &caps[1]);
        if let Some(args) = caps.get(2) {
            cmd.push(' ');
            cmd.push_str(args.as_str());
        }
        Some(cmd)
    }
}
