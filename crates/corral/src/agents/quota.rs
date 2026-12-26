//! Local quota snapshots, in the order used by the public query.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Read},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

mod agy;
mod claude;
mod codex;
pub(crate) use agy::refresh;
pub(crate) use claude::save;

#[derive(Serialize, Deserialize)]
struct Window {
    id: String,
    group: Option<String>,
    minutes: Option<u64>,
    used_percent: Option<f64>,
    resets_at: Option<i64>,
    at: f64,
}

type Sample = Result<Vec<Window>, ()>;

fn directory() -> PathBuf {
    crate::state::home().join(".quota")
}

fn prepare() -> io::Result<PathBuf> {
    let dir = directory();
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    if dir.is_symlink() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(dir)
}

fn cached<T: serde::de::DeserializeOwned>(name: &str) -> io::Result<Option<T>> {
    read_json(&directory().join(name), libc::O_NOFOLLOW)
}

// Both quota polling and startup must stay bounded even for a damaged file or FIFO.
pub(super) fn read_json<T: serde::de::DeserializeOwned>(
    path: &Path,
    flags: i32,
) -> io::Result<Option<T>> {
    let file = match fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | flags)
        .open(path)
    {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > 1 << 20 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    file.take(1 << 20).read_to_end(&mut bytes)?;
    Ok(Some(serde_json::from_slice(&bytes)?))
}

fn percent(value: &Value) -> Option<f64> {
    value.as_f64().filter(|v| (0.0..=100.0).contains(v))
}

fn provider(name: &str, sample: Sample, now: f64) -> Value {
    let failed = sample.is_err();
    let mut windows = sample.unwrap_or_default();
    for w in &mut windows {
        let end = w
            .resets_at
            .map(|t| t as f64)
            .or_else(|| w.minutes.map(|m| w.at + m as f64 * 60.0));
        let future_cache = matches!(name, "claude" | "agy") && w.at > now;
        if future_cache || end.is_some_and(|t| now >= t) {
            w.used_percent = None;
            w.resets_at = None;
        }
    }
    let reason = if !windows.is_empty() {
        None
    } else if failed {
        Some("failed")
    } else if crate::integration::find(name).is_none() {
        Some("not_installed")
    } else {
        Some("no_data")
    };
    json!({"name":name,"reason":reason,"windows":windows})
}

pub(crate) fn query() -> Value {
    let now = crate::now();
    let providers = [
        provider("claude", claude::read(), now),
        provider("codex", codex::read(), now),
        provider("agy", agy::read(now), now),
    ];
    json!({"ok":true,"now":now,"providers":providers})
}
