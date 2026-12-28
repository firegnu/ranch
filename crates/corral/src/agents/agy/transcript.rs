//! agy appends even after a rewind, reusing the discarded step numbers.
use super::super::transcript::{Rows, missing_file, whole_seconds};
use crate::transcript::{Change, Item, Page};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::File,
    io,
    path::{Path, PathBuf},
};

pub(super) fn locate(dir: &Path, snap: &Value) -> io::Result<Option<PathBuf>> {
    let home = std::env::var_os("HOME").ok_or_else(|| io::Error::other("missing HOME"))?;
    let session = snap["main_session"]
        .as_str()
        .filter(|id| !matches!(*id, "" | "." | "..") && !id.contains('/'))
        .ok_or_else(|| io::Error::other("invalid session id"))?;
    let path = PathBuf::from(home)
        .join(".gemini/antigravity-cli/brain")
        .join(session)
        .join(".system_generated/logs/transcript_full.jsonl");
    if path.try_exists()? {
        return Ok(Some(path));
    }
    missing_file(dir, snap, |_| false)
}

pub(super) fn read(file: &File, snap: &Value, page: &mut Page) -> io::Result<()> {
    let mut rows = Rows::new(file, page.size);
    let mut chat = Conversation::default();
    let mut minimum = None;
    let mut more = true;
    let session = snap["main_session"].as_str().unwrap_or_default();
    // Even a full page must check the join between new steps and the old tail.
    while more && chat.needs_earlier(page)
        || page.needs_settings(rows.end())
        || page
            .checkpoint
            .is_some_and(|c| rows.end() > c || minimum.is_some_and(|(_, end)| end > c))
    {
        let Some((end, row)) = rows.next()? else {
            break;
        };
        let (Some(step), Some(at), Some(kind)) = (
            row["step_index"].as_u64(),
            row["created_at"].as_str().and_then(whole_seconds),
            row["type"].as_str(),
        ) else {
            continue;
        };
        if let Some((lowest, child)) = minimum
            && step >= lowest
        {
            if page.rewind(child) {
                break;
            }
            continue;
        }
        minimum = Some((step, end));
        if kind == "PLANNER_RESPONSE" && page.needs_settings(end) && row["model"].is_string() {
            page.set_settings(&row["model"], &Value::Null);
        }
        if more && end <= page.end {
            more = chat.visit(page, session, (step, end), at as f64, kind, &row);
        }
    }
    Ok(())
}

#[derive(Default)]
struct Conversation {
    results: HashMap<u64, Outcome>,
    background: HashMap<u64, Outcome>,
    closed: Option<u64>,
    later_response: bool,
    cancellation: Option<(u64, f64)>,
}

impl Conversation {
    fn active(&self, page: &Page) -> bool {
        self.closed.is_none() && page.active
    }

    fn was_active(&self, page: &Page) -> bool {
        page.was_active && self.closed.is_none_or(|end| Some(end) > page.since)
    }

    fn needs_earlier(&self, page: &Page) -> bool {
        let Some(since) = page.since else { return true };
        page.resuming()
            || page.needs_before()
            || self.active(page) != self.was_active(page)
            || self
                .results
                .values()
                .chain(self.background.values())
                .any(|r| r.end > since)
    }

    fn visit(
        &mut self,
        page: &mut Page,
        session: &str,
        (step, end): (u64, u64),
        at: f64,
        kind: &str,
        row: &Value,
    ) -> bool {
        let content = row["content"].as_str().unwrap_or_default();
        // Parallel results may arrive in separate polls. Walking backwards
        // leaves the first cancellation as the stable event for this step.
        if matches!(kind, "GENERIC" | "PLANNER_RESPONSE") && row["status"] == "CANCELED" {
            self.closed = Some(end);
            self.cancellation = Some((end, at));
        }
        let item = match kind {
            "USER_INPUT" => {
                let Some((_, rest)) = content.split_once("<USER_REQUEST>") else {
                    return true;
                };
                let Some((text, _)) = rest.rsplit_once("</USER_REQUEST>") else {
                    return true;
                };
                let text = text.strip_prefix('\n').unwrap_or(text);
                self.closed = Some(end);
                self.later_response = false;
                self.cancellation = None;
                Item::User(text.strip_suffix('\n').unwrap_or(text), 0)
            }
            "SYSTEM_MESSAGE" => {
                if let Some((task, result)) = background(session, content, end, page.details()) {
                    self.background.entry(task).or_insert(result);
                }
                return true;
            }
            "GENERIC" => {
                let result = self
                    .background
                    .remove(&step)
                    .filter(|_| row["status"] == "RUNNING")
                    .unwrap_or_else(|| outcome(row, end, page.details()));
                self.results.insert(step, result);
                return true;
            }
            "PLANNER_RESPONSE" => {
                self.later_response = true;
                let calls = row["tool_calls"].as_array().map_or(&[][..], Vec::as_slice);
                if let Some((offset, time)) = self.cancellation.take()
                    && !page.push(
                        (offset, 2 + calls.len()),
                        time,
                        false,
                        Item::Event("interrupted", None),
                    )
                {
                    return false;
                }
                for (i, call) in calls.iter().enumerate().rev() {
                    let result = step
                        .checked_add(i as u64 + 1)
                        .and_then(|n| self.results.remove(&n));
                    let pending = result.as_ref().is_none_or(|r| r.status.is_none());
                    let changed = result.as_ref().is_some_and(|r| Some(r.end) > page.since)
                        || pending && self.active(page) != self.was_active(page);
                    let tool = tool(call, result.as_ref(), self.active(page), page.details());
                    if !page.push((end, 2 + i), at, changed, tool) {
                        return false;
                    }
                }
                if !content.is_empty() && !page.push((end, 1), at, false, Item::Assistant(content))
                {
                    return false;
                }
                if row["thinking"].as_str().is_none_or(str::is_empty) {
                    return true;
                }
                Item::Thinking(None)
            }
            "ERROR_MESSAGE" => {
                if self.later_response || self.active(page) {
                    return true;
                }
                self.later_response = true;
                return page.push(
                    (end, 0),
                    at,
                    self.was_active(page),
                    Item::Event("error", row["error"].as_str()),
                );
            }
            "CHECKPOINT" => Item::Event("compacted", None),
            _ => Item::Other,
        };
        page.push((end, 0), at, false, item)
    }
}

struct Outcome {
    end: u64,
    status: Option<&'static str>,
    seconds: Option<f64>,
    output: Option<String>,
    counts: Option<(usize, usize)>,
}

fn outcome(row: &Value, end: u64, details: bool) -> Outcome {
    let status = match row["status"].as_str() {
        Some("ERROR" | "CANCELED") => Some("failed"),
        Some("DONE") if row["exit_code"].as_i64().is_some_and(|c| c != 0) => Some("failed"),
        Some("DONE") => Some("ok"),
        _ => None,
    };
    let content = row["content"].as_str().unwrap_or_default();
    let mut lines = content.lines();
    let start = lines
        .next()
        .and_then(|s| s.strip_prefix("Created At: "))
        .and_then(whole_seconds);
    let stop = lines
        .next()
        .and_then(|s| s.strip_prefix("Completed At: "))
        .and_then(whole_seconds);
    let seconds = start
        .zip(stop)
        .filter(|(a, b)| status.is_some() && b >= a)
        .map(|(a, b)| (b - a) as f64);
    let counts = content.split_once("(+").and_then(|(_, rest)| {
        let (added, rest) = rest.split_once("/-")?;
        let (removed, _) = rest.split_once(" lines)")?;
        Some((added.parse().ok()?, removed.parse().ok()?))
    });
    let output = if details {
        row["error"]
            .as_str()
            .or_else(|| row["content"].as_str())
            .map(str::to_owned)
    } else {
        None
    };
    Outcome {
        end,
        status,
        seconds,
        output,
        counts,
    }
}

fn background(session: &str, content: &str, end: u64, details: bool) -> Option<(u64, Outcome)> {
    let (_, rest) = content.split_once("Task id \"")?;
    let (number, rest) = rest
        .strip_prefix(session)?
        .strip_prefix("/task-")?
        .split_once("\" ")?;
    let (canceled, body) = if let Some(s) = rest.strip_prefix("finished with result:") {
        (false, s)
    } else {
        (true, rest.strip_prefix("was canceled with result:")?)
    };
    let body = body.strip_prefix('\n').unwrap_or(body);
    let body = body
        .rsplit_once("\n</SYSTEM_MESSAGE>")
        .map_or(body, |(s, _)| s);
    let body = body
        .rsplit_once("\nLog: file://")
        .filter(|(_, path)| !path.contains('\n'))
        .map_or(body, |(s, _)| s);
    let seconds = body
        .lines()
        .find_map(|s| duration(s.strip_prefix("Duration: ")?));
    let code = body.lines().find_map(|s| {
        s.strip_prefix("Command exited with code ")?
            .strip_suffix('.')?
            .parse::<i64>()
            .ok()
    });
    let failed = canceled || code.is_some_and(|c| c != 0);
    Some((
        number.parse().ok()?,
        Outcome {
            end,
            status: Some(if failed { "failed" } else { "ok" }),
            seconds,
            output: details.then(|| body.to_owned()),
            counts: None,
        },
    ))
}

fn duration(s: &str) -> Option<f64> {
    let mut rest = s;
    let mut total = 0.;
    for (unit, factor) in [('h', 3600.), ('m', 60.), ('s', 1.)] {
        if let Some((n, tail)) = rest.split_once(unit) {
            total += n.parse::<u64>().ok()? as f64 * factor;
            rest = tail;
        }
    }
    (!s.is_empty() && rest.is_empty()).then_some(total)
}

fn tool<'a>(call: &'a Value, result: Option<&'a Outcome>, active: bool, details: bool) -> Item<'a> {
    let name = call["name"].as_str().unwrap_or_default();
    let input = &call["args"];
    let path = input["Path"].as_str();
    let (action, target) = match name {
        "run_command" => ("run", input["CommandLine"].as_str()),
        "read_file" => ("read", path),
        "edit_file" | "write_file" => ("edit", path),
        _ => ("other", None),
    };
    let status =
        result
            .and_then(|r| r.status)
            .unwrap_or(if active { "running" } else { "unknown" });
    let mut changes = vec![];
    let mut counts = None;
    if status == "ok"
        && let Some(file) = path
    {
        if name == "edit_file" {
            counts = result.and_then(|r| r.counts);
            if details {
                let edits = input["Edits"]
                    .as_array()
                    .map_or(std::slice::from_ref(input), Vec::as_slice);
                changes.extend(edits.iter().map(|e| Change {
                    truncated: false,
                    file,
                    old: e["Target"].as_str(),
                    new: e["Replacement"].as_str(),
                }));
            }
        } else if name == "write_file" && details {
            changes.push(Change {
                truncated: false,
                file,
                old: None,
                new: input["Content"].as_str(),
            });
        }
    }
    Item::Tool {
        name,
        action,
        target,
        status,
        seconds: result.and_then(|r| r.seconds),
        counts,
        input,
        output: result.and_then(|r| r.output.as_deref()),
        persisted: false,
        changes,
    }
}
