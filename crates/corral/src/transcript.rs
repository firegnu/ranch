//! Read-only conversation pages. Adapters visit items newest first, joining any
//! later results to the original item before applying the page boundary.
use crate::{Error, Result, agents, events, state};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    fs::{File, OpenOptions},
    io,
    os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt},
    path::Path,
};

pub(crate) type Reader = fn(&File, &Value, &mut Page) -> io::Result<()>;
// Record end, block, and (only for extra items in a block) part number.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Position(
    i64,
    usize,
    #[serde(default, skip_serializing_if = "Option::is_none")] Option<usize>,
);
const LIST: usize = 64 * 1024;
const DETAIL: usize = 256 * 1024;
const PAGE: usize = 2 * 1024 * 1024 - 4096; // leave space for envelope and cursors

#[derive(Clone)]
pub(crate) struct Change<'a> {
    pub file: &'a str,
    pub old: Option<&'a str>,
    pub new: Option<&'a str>,
    pub truncated: bool,
}

#[derive(Clone)]
pub(crate) enum Item<'a> {
    User(&'a str, usize),
    Assistant(&'a str),
    Thinking(Option<f64>),
    Command {
        source: &'a str,
        text: &'a str,
        output: Option<&'a str>,
        truncated: bool,
    },
    Tool {
        name: &'a str,
        action: &'a str,
        target: Option<&'a str>,
        status: &'a str,
        seconds: Option<f64>,
        counts: Option<(usize, usize)>,
        input: &'a Value,
        output: Option<&'a str>,
        persisted: bool,
        changes: Vec<Change<'a>>,
    },
    Event(&'a str, Option<&'a str>),
    Other,
}

fn clip(s: &str, max: usize) -> &str {
    &s[..s.floor_char_boundary(max)]
}

impl Item<'_> {
    fn render(self, limit: usize) -> (Value, Value) {
        let details = limit > 0;
        let part = |text: Option<&str>, truncated: bool| {
            text.map_or(
                Value::Null,
                |s| json!({"text":clip(s,limit),"truncated":truncated || s.len()>limit}),
            )
        };
        let mut detail = if details {
            json!({"input":null,"output":null,"changes":null})
        } else {
            Value::Null
        };
        let mut message = |kind: &str, text: &str| {
            if details && text.len() > LIST {
                detail["text"] = part(Some(text), false);
            }
            json!({"kind":kind,"text":clip(text,LIST),"truncated":text.len()>LIST})
        };
        let item = match self {
            Self::User(text, images) => {
                let mut v = message("user", text);
                v["images"] = json!(images);
                v
            }
            Self::Assistant(text) => message("assistant", text),
            Self::Command {
                source,
                text,
                output,
                truncated,
            } => {
                let mut v = message("command", text);
                v["source"] = json!(source);
                if details {
                    detail["output"] = part(output, truncated);
                }
                v
            }
            Self::Thinking(seconds) => json!({"kind":"thinking","seconds":seconds}),
            Self::Event(event, Some(text)) => {
                let mut v = message("event", text);
                v["event"] = json!(event);
                v
            }
            Self::Event(event, None) => json!({"kind":"event","event":event,"text":null}),
            Self::Tool {
                name,
                action,
                target,
                status,
                seconds,
                counts,
                input,
                output,
                persisted,
                changes,
            } => {
                if details {
                    if !input.is_null() {
                        detail["input"] = part(Some(&input.to_string()), false);
                    }
                    detail["output"] = part(output, persisted);
                    if !changes.is_empty() {
                        detail["changes"] = Value::Array(
                            changes
                                .into_iter()
                                .map(|c| json!({"file":c.file,"old":part(c.old,c.truncated),"new":part(c.new,c.truncated)}))
                                .collect(),
                        );
                    }
                }
                json!({"kind":"tool","tool":clip(name,LIST),"action":action,
                    "target":target.map(|s|clip(s,4096)),"truncated":target.is_some_and(|s|s.len()>4096),
                    "status":status,"seconds":seconds,"added":counts.map(|n|n.0),"removed":counts.map(|n|n.1)})
            }
            Self::Other => json!({"kind":"other","text":null}),
        };
        (item, detail)
    }
}

// An overflowing delta drains a fixed snapshot before following further
// appends. A result can change an item far before the first new record.
#[derive(Serialize, Deserialize, Clone, Copy)]
struct Point {
    len: u64,
    active: bool,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Settings {
    pub model: Option<String>,
    pub effort: Option<String>,
    pub fallback_model: Option<String>,
}
#[derive(Serialize, Deserialize)]
struct Cursor {
    point: Point,
    before: Option<Position>,
    resume: Option<(Point, Position)>,
    #[serde(default)] // Old cursors parse, then fail the updated checksum once.
    settings: Settings,
    check: String,
}
fn digest(bytes: impl AsRef<[u8]>) -> String {
    B64.encode(&Sha256::digest(bytes)[..16])
}
impl Cursor {
    fn parse(text: &str) -> Result<Self> {
        B64.decode(text)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or_else(|| usage("invalid transcript cursor"))
    }

    fn checksum(&self, identity: &str, file: Option<&File>) -> io::Result<String> {
        let len = self.point.len;
        let mut tail = vec![0; len.min(4096) as usize];
        if let Some(file) = file {
            let start = len - tail.len() as u64;
            file.read_exact_at(&mut tail, start)?;
        }
        Ok(digest(
            json!([
                identity,
                self.point,
                self.before,
                self.resume,
                self.settings,
                digest(tail)
            ])
            .to_string(),
        ))
    }

    fn encode(mut self, identity: &str, file: Option<&File>) -> io::Result<String> {
        self.check = self.checksum(identity, file)?;
        Ok(B64.encode(serde_json::to_vec(&self).unwrap()))
    }
}

pub(crate) struct Page<'a> {
    identity: &'a str,
    file_base: i64,
    pub size: u64,
    pub end: u64,
    pub active: bool,
    pub since: Option<u64>,
    pub checkpoint: Option<u64>,
    pub was_active: bool,
    pub settings: Settings,
    found_settings: bool,
    pending_end: u64,
    before: Option<Position>,
    through: Option<Position>,
    item: Option<&'a str>,
    limit: usize,
    bytes: usize,
    items: VecDeque<(Position, Value, usize)>,
    detail: Value,
    reset: bool,
    more: bool,
    older: bool,
}

impl Page<'_> {
    /// Place an older file's retained prefix immediately before this one.
    /// Current-file offsets (including the polling checkpoint) stay unchanged.
    pub fn previous_file(&mut self, len: u64) {
        self.file_base -= len as i64;
    }

    pub fn rewind(&mut self, offset: u64) -> bool {
        self.reset = self.checkpoint.is_some_and(|c| offset > c);
        self.reset
    }

    pub fn details(&self) -> bool {
        self.item.is_some()
    }

    pub fn resuming(&self) -> bool {
        self.through.is_some()
    }

    /// Settings follow the live tail, even when the items are from an older page.
    pub fn needs_settings(&self, end: u64) -> bool {
        !self.details()
            && !self.found_settings
            && self
                .checkpoint
                .is_none_or(|c| self.file_base == 0 && end > c)
    }

    pub fn set_settings(&mut self, model: &Value, effort: &Value) {
        self.settings.model = model.as_str().map(str::to_owned);
        self.settings.effort = effort.as_str().map(str::to_owned);
        self.found_settings = true;
    }

    /// While draining a split delta, a suffix of settings-only records
    /// doesn't leave another page of items to fetch.
    pub fn settings_record(&mut self, start: u64, end: u64) {
        if end > self.end && end == self.pending_end {
            self.pending_end = start;
        }
    }

    /// For a nonempty delta look one item further back, just as on the
    /// initial page. An idle poll doesn't need to locate the predecessor.
    pub fn needs_before(&self) -> bool {
        !self.items.is_empty() && !self.older
    }

    /// Return false once the caller has everything it needs. An update
    /// to a previous item uses that item's original position and id.
    pub fn push(&mut self, pos: (u64, usize), at: f64, changed: bool, item: Item<'_>) -> bool {
        self.push_part(pos, 0, at, changed, item)
    }

    pub fn push_part(
        &mut self,
        pos: (u64, usize),
        part: usize,
        at: f64,
        changed: bool,
        item: Item<'_>,
    ) -> bool {
        let pos = Position(
            self.file_base + pos.0 as i64,
            pos.1,
            (part > 0).then_some(part),
        );
        if self.before.is_some_and(|p| pos >= p) {
            return true;
        }
        if self.through.is_some_and(|p| pos <= p) {
            self.older = true;
            return false;
        }
        // Previous prefixes are immutable. Only offsets within the current
        // file can signal updates past this checkpoint.
        if let Some(since) = self.since
            && (self.file_base < 0 || pos.0 <= since as i64 && !changed)
        {
            self.older = true;
            return true;
        }
        let mut id = format!("{}.{}.{}", self.identity, pos.0, pos.1);
        if let Some(part) = pos.2 {
            id.push_str(&format!(".{part}"));
        }
        if self.item.is_some_and(|wanted| wanted != id) {
            return true;
        }
        // Control characters can expand sixfold in JSON. Only shorten
        // detail strings further if the encoded reply would overflow.
        let (mut value, detail) = if self.details() {
            let (v, d) = item.clone().render(DETAIL);
            if v.to_string().len() + d.to_string().len() > PAGE {
                item.render(LIST)
            } else {
                (v, d)
            }
        } else {
            item.render(0)
        };
        value["id"] = json!(id);
        value["at"] = json!(at);
        let bytes = value.to_string().len() + 1;
        if self.since.is_none() && (self.items.len() == self.limit || self.bytes + bytes > PAGE) {
            self.older = true;
            return false;
        }
        self.detail = detail;
        self.older = false;
        self.items.push_front((pos, value, bytes));
        self.bytes += bytes;
        // Walking backwards for --after: keep the oldest page of the delta.
        while self.items.len() > self.limit || self.bytes > PAGE {
            self.bytes -= self.items.pop_back().unwrap().2;
            self.more = true;
        }
        self.item.is_none()
    }
}

fn usage(message: &str) -> Error {
    Error::new(1, "usage", message)
}
fn unreadable(e: io::Error) -> Error {
    Error::new(1, "transcript_unreadable", e)
}

pub(crate) fn query(
    name: &str,
    limit: Option<&str>,
    after: Option<&str>,
    before: Option<&str>,
    item: Option<&str>,
) -> Result<Value> {
    if after.is_some() && before.is_some() || item.is_some() && limit.or(after).or(before).is_some()
    {
        return Err(usage("conflicting transcript options"));
    }
    let limit = limit
        .unwrap_or("50")
        .parse::<usize>()
        .ok()
        .filter(|n| (1..=200).contains(n))
        .ok_or_else(|| usage("limit must be between 1 and 200"))?;
    let mut cursor = after.or(before).map(Cursor::parse).transpose()?;
    let pen = state::require(name, json!({"op":"status"}))?;
    let dir = state::dir(name)?;
    let meta = state::read(dir.join("meta.json"));
    let kind = meta["kind"].as_str().unwrap_or("");
    let (adapter, reader) = agents::find(kind)
        .and_then(|a| a.transcript().map(|reader| (a, reader)))
        .ok_or_else(|| Error::new(9, "unsupported", "agent does not support transcript"))?;
    let instance = pen["instance"].as_str().unwrap_or("");
    let snap = events::snapshot(
        &dir,
        instance,
        Path::new(meta["cwd"].as_str().unwrap_or("")),
        kind,
        false,
    )?;
    let session = &snap["main_session"];
    let mut out = json!({"ok":true,"name":name,"instance":instance,"session":session});
    let mut file = None;
    let mut size = 0;
    let mut file_id = None;
    let path = if session.is_null() {
        None
    } else if let Some(path) = snap["transcript_path"].as_str() {
        Some(path.into())
    } else {
        adapter.locate_transcript(&dir, &snap).map_err(unreadable)?
    };
    if let Some(path) = path {
        let f = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)
            .map_err(unreadable)?;
        let info = f.metadata().map_err(unreadable)?;
        if !info.is_file() {
            return Err(Error::new(
                1,
                "transcript_unreadable",
                "expected regular file",
            ));
        }
        file_id = Some((info.dev(), info.ino()));
        size = info.len();
        file = Some(f);
    }
    let file = file.as_ref();
    let identity = digest(json!([name, instance, session, file_id]).to_string());
    let now = Point {
        len: size,
        active: snap["turn_open"] == true,
    };
    let mut reset = false;
    if let Some(c) = &cursor
        && (c.point.len > size
            || c.before.is_some() != before.is_some()
            || c.check != c.checksum(&identity, file).map_err(unreadable)?)
    {
        reset = true;
        cursor = None;
    }
    loop {
        let c = cursor.as_ref();
        let resume = c.and_then(|c| c.resume);
        let point = c.filter(|_| resume.is_some()).map_or(now, |c| c.point);
        let from = c
            .filter(|c| c.before.is_none())
            .map(|c| resume.map_or(c.point, |r| r.0));
        let mut page = Page {
            identity: &identity,
            file_base: 0,
            size,
            end: point.len,
            active: point.active,
            since: from.map(|p| p.len),
            checkpoint: c.map(|c| c.point.len),
            was_active: from.is_some_and(|p| p.active),
            settings: c.map(|c| c.settings.clone()).unwrap_or_default(),
            found_settings: false,
            pending_end: size,
            before: c.and_then(|c| c.before),
            through: resume.map(|r| r.1),
            item,
            limit,
            bytes: 0,
            items: VecDeque::new(),
            detail: Value::Null,
            more: false,
            older: false,
            reset: false,
        };
        if let Some(f) = file {
            reader(f, &snap, &mut page).map_err(unreadable)?;
        }
        if page.reset && cursor.is_some() {
            cursor = None;
            reset = true;
            continue;
        }
        if item.is_some() {
            let Some((_, value, _)) = page.items.pop_front() else {
                return Err(Error::new(
                    1,
                    "item_not_found",
                    "no such item in this session",
                ));
            };
            out["item"] = value;
            out["detail"] = page.detail;
            return Ok(out);
        }
        let resume = if page.more {
            Some((from.unwrap(), page.items.back().unwrap().0))
        } else {
            None
        };
        // Cache only settings covered by the cursor's file checksum.
        let (point, settings) = match c {
            Some(c) if page.pending_end > point.len => (point, &c.settings),
            _ => (Point { len: size, ..point }, &page.settings),
        };
        let encode = |before, resume| {
            Cursor {
                point,
                before,
                resume,
                settings: settings.clone(),
                check: String::new(),
            }
            .encode(&identity, file)
            .map_err(unreadable)
        };
        out["reset"] = json!(reset);
        out["model"] = json!(
            page.settings
                .model
                .as_ref()
                .or(page.settings.fallback_model.as_ref())
        );
        out["effort"] = json!(page.settings.effort);
        out["after"] = json!(encode(None, resume)?);
        out["before"] = if page.older
            && let Some((pos, _, _)) = page.items.front()
        {
            json!(encode(Some(*pos), None)?)
        } else {
            Value::Null
        };
        out["more"] = json!(page.more || size > point.len || now.active != point.active);
        out["items"] = Value::Array(page.items.into_iter().map(|(_, v, _)| v).collect());
        return Ok(out);
    }
}
