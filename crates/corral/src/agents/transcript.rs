//! Bounded reads of the main session's JSONL transcript (R24, R63).
pub(super) mod tree;
use serde_json::Value;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

/// Return the open file too, so a session check reads the same file even after a rename.
pub(super) fn tail(snapshot: &Value) -> Option<(File, Vec<u8>)> {
    let (file, mut bytes) =
        bounded_tail(snapshot["transcript_path"].as_str()?.as_ref(), 64 * 1024)?;
    // A partial append is not evidence. Try again at the next poll.
    if bytes.pop()? != b'\n' {
        return None;
    }
    Some((file, bytes))
}

pub(super) fn bounded_tail(path: &std::path::Path, limit: u64) -> Option<(File, Vec<u8>)> {
    // Validate the opened FD, including symlink targets, without waiting for a FIFO writer.
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() {
        return None;
    }
    // Bound both I/O and allocation, even if the agent appends while we read.
    let start = metadata.len().saturating_sub(limit);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    (&mut file).take(limit).read_to_end(&mut bytes).ok()?;
    if start > 0 {
        bytes.drain(..=bytes.iter().position(|b| *b == b'\n')?);
    }
    Some((file, bytes))
}

/// UTC ISO timestamps with milliseconds. Reject other formats and invalid dates.
pub(super) fn timestamp(text: &str) -> Option<f64> {
    if text.len() != 24
        || !text.is_ascii()
        || &text[4..5] != "-"
        || &text[7..8] != "-"
        || &text[10..11] != "T"
        || &text[13..14] != ":"
        || &text[16..17] != ":"
        || &text[19..20] != "."
        || &text[23..24] != "Z"
    {
        return None;
    }
    let number = |a, b| {
        let part = &text[a..b];
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse::<i32>().ok())
            .flatten()
    };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = number(0, 4)? - 1900;
    tm.tm_mon = number(5, 7)? - 1;
    tm.tm_mday = number(8, 10)?;
    tm.tm_hour = number(11, 13)?;
    tm.tm_min = number(14, 16)?;
    tm.tm_sec = number(17, 19)?;
    let original = (
        tm.tm_year, tm.tm_mon, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec,
    );
    let seconds = unsafe { libc::timegm(&mut tm) };
    if original
        != (
            tm.tm_year, tm.tm_mon, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec,
        )
    {
        return None;
    }
    Some(seconds as f64 + f64::from(number(20, 23)?) / 1000.0)
}

// Keep whole seconds, accepting optional fractional seconds and a UTC offset.
pub(super) fn whole_seconds(text: &str) -> Option<i64> {
    let (date, rest) = text.split_at_checked(19)?;
    let zone = if let Some(s) = rest.strip_prefix('.') {
        if !s.as_bytes().first()?.is_ascii_digit() {
            return None;
        }
        s.trim_start_matches(|c: char| c.is_ascii_digit())
    } else {
        rest
    };
    let offset = match zone.as_bytes() {
        b"Z" => 0,
        [sign @ (b'+' | b'-'), a, b, b':', c, d]
            if [a, b, c, d].iter().all(|x| x.is_ascii_digit()) =>
        {
            let h = (a - b'0') * 10 + (b - b'0');
            let m = (c - b'0') * 10 + (d - b'0');
            if h > 23 || m > 59 {
                return None;
            }
            (i64::from(h) * 3600 + i64::from(m) * 60) * if *sign == b'-' { -1 } else { 1 }
        }
        _ => return None,
    };
    Some(timestamp(&format!("{date}.000Z"))? as i64 - offset)
}

pub(super) fn missing_file(
    dir: &Path,
    snap: &Value,
    settled: impl Fn(&Value) -> bool,
) -> std::io::Result<Option<PathBuf>> {
    // turn_started and reply can belong to a previous session.
    // Only on a miss, check this session's settled events up to the snapshot.
    let events = File::open(dir.join("events"))?;
    let mut rows = Rows::new(&events, snap["offset"].as_u64().unwrap_or_default());
    while let Some((_, e)) = rows.next()? {
        if e["inst"] == snap["inst"]
            && e["session_id"] == snap["main_session"]
            && (settled(&e)
                || matches!(e["ev"].as_str(), Some("Stop" | "StopFailure" | "Interrupt")))
        {
            return Err(std::io::Error::other("missing transcript file"));
        }
    }
    Ok(None)
}

#[derive(Default)]
pub(super) struct Edit {
    pub counts: Option<(usize, usize)>,
    pub old: Option<String>,
    pub new: Option<String>,
}

impl Edit {
    pub fn unified(diff: &str, details: bool) -> Self {
        // File headers are outside hunks. Inside a hunk even "---" is a removal.
        let lines = diff
            .split_inclusive('\n')
            .skip_while(|s| !s.starts_with("@@"))
            .filter_map(|line| Some((line.as_bytes()[0], line.get(1..)?)));
        Self::from_lines(lines, details)
    }

    pub fn from_lines<'a>(lines: impl Iterator<Item = (u8, &'a str)>, details: bool) -> Self {
        let (mut old, mut new) = (details.then(String::new), details.then(String::new));
        let (mut added, mut removed) = (0, 0);
        for (prefix, line) in lines {
            match prefix {
                b'+' => added += 1,
                b'-' => removed += 1,
                b' ' => {}
                _ => continue,
            }
            if prefix != b'+'
                && let Some(old) = &mut old
            {
                old.push_str(line);
            }
            if prefix != b'-'
                && let Some(new) = &mut new
            {
                new.push_str(line);
            }
        }
        Self {
            counts: Some((added, removed)),
            old,
            new,
        }
    }
}

/// Complete JSONL records in reverse order. Offsets include the newline, so a
/// partial record at a check point becomes new only when its writer finishes.
pub(super) struct Rows<'a> {
    file: &'a File,
    start: u64,
    buf: Vec<u8>,
}

impl<'a> Rows<'a> {
    pub(super) fn new(file: &'a File, end: u64) -> Self {
        Self {
            file,
            start: end,
            buf: vec![],
        }
    }

    pub(super) fn end(&self) -> u64 {
        self.start + self.buf.len() as u64
    }

    pub(super) fn next(&mut self) -> std::io::Result<Option<(u64, Value)>> {
        self.next_matching(0, |_| true)
    }

    /// Skip irrelevant complete lines before parsing, stopping at the polling boundary.
    pub(super) fn next_matching(
        &mut self,
        since: u64,
        keep: impl Fn(&[u8]) -> bool,
    ) -> std::io::Result<Option<(u64, Value)>> {
        use std::os::unix::fs::FileExt;
        loop {
            if self.end() <= since {
                return Ok(None);
            }
            let n = self.buf.len();
            let previous = self.buf[..n.saturating_sub(1)]
                .iter()
                .rposition(|&b| b == b'\n');
            if previous.is_none() && self.start > 0 {
                // Grow geometrically only for records crossing several blocks.
                let add = self.start.min(n.max(64 * 1024) as u64) as usize;
                self.start -= add as u64;
                self.buf.resize(n + add, 0);
                self.buf.copy_within(..n, add);
                self.file.read_exact_at(&mut self.buf[..add], self.start)?;
                continue;
            }
            let begin = previous.map_or(0, |i| i + 1);
            let end = self.end();
            let line = &self.buf[begin..];
            let row = line
                .strip_suffix(b"\n")
                .filter(|s| keep(s))
                .and_then(|s| serde_json::from_slice(s).ok());
            self.buf.truncate(begin);
            if let Some(row) = row {
                return Ok(Some((end, row)));
            }
        }
    }
}
