//! Bounded reads of the main session's JSONL transcript (R24, R63).
use serde_json::Value;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    os::unix::fs::OpenOptionsExt,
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

/// Claude and Codex write UTC ISO timestamps with milliseconds. Reject other formats and invalid dates.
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
