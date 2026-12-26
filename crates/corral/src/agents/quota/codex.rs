use super::{Sample, Window, percent};
use crate::agents::transcript;
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

// Rollouts live in sessions/YYYY/MM/DD, but an old session can be resumed today.
// Visit recent dates first within a directory budget, then rank files by mtime.
fn collect(
    dir: &Path,
    depth: usize,
    left: &mut usize,
    files: &mut Vec<(SystemTime, PathBuf)>,
) -> std::io::Result<()> {
    let mut dirs = Vec::new();
    for entry in fs::read_dir(dir)?.take(*left) {
        *left -= 1;
        let entry = entry?;
        let ty = entry.file_type()?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if ty.is_dir() && depth < 3 && name.bytes().all(|b| b.is_ascii_digit()) {
            dirs.push(entry.path());
        } else if ty.is_file()
            && name.starts_with("rollout-")
            && name.ends_with(".jsonl")
            && let Ok(t) = entry.metadata().and_then(|m| m.modified())
        {
            files.push((t, entry.path()));
        }
    }
    dirs.sort_unstable();
    for path in dirs.iter().rev() {
        if *left == 0 {
            break;
        }
        collect(path, depth + 1, left, files)?;
    }
    Ok(())
}

fn latest(path: &Path) -> Sample {
    let (_, bytes) = transcript::bounded_tail(path, 64 * 1024).ok_or(())?;
    for line in bytes.rsplit(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        let record: Value = match serde_json::from_slice(line) {
            // A writer may still be appending the last event. Use the preceding sample.
            Err(e) if e.is_eof() && !bytes.ends_with(b"\n") && bytes.ends_with(line) => continue,
            other => other.map_err(|_| ())?,
        };
        let payload = &record["payload"];
        if record["type"] != "event_msg" || payload["type"] != "token_count" {
            continue;
        }
        let limits = &payload["rate_limits"];
        if limits.is_null() {
            continue;
        }
        if !limits.is_object()
            || (limits.get("primary").is_none() && limits.get("secondary").is_none())
        {
            return Err(());
        }
        let at = transcript::timestamp(record["timestamp"].as_str().ok_or(())?).ok_or(())?;
        let mut windows = Vec::new();
        for id in ["primary", "secondary"] {
            let w = &limits[id];
            if w.is_null() {
                continue;
            }
            if !w.is_object() {
                return Err(());
            }
            windows.push(Window {
                id: id.into(),
                group: None,
                minutes: w["window_minutes"].as_u64().filter(|&m| m > 0),
                used_percent: percent(&w["used_percent"]),
                resets_at: w["resets_at"].as_i64(),
                at,
            });
        }
        if !windows.is_empty() {
            return Ok(windows);
        }
    }
    Ok(vec![])
}

pub(super) fn read() -> Sample {
    let home = env::var_os("CODEX_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".codex"));
    let mut files = Vec::new();
    let mut budget = 4096;
    let mut failed = collect(&home.join("sessions"), 0, &mut budget, &mut files)
        .is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound);
    files.sort_unstable_by_key(|(t, _)| std::cmp::Reverse(*t));
    let mut best = Vec::<Window>::new();
    for (_, path) in files.iter().take(8) {
        match latest(path) {
            Err(()) => failed = true,
            Ok(w) if !w.is_empty() && (best.is_empty() || w[0].at > best[0].at) => best = w,
            _ => {}
        }
    }
    if failed && best.is_empty() {
        Err(())
    } else {
        Ok(best)
    }
}
