use super::{Sample, Window, cached, percent, prepare};
use crate::agents::transcript;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, io::Read, path::Path};

const CACHE: &str = "claude.json";

#[derive(Serialize, Deserialize)]
struct Snapshot {
    at: f64,
    limits: BTreeMap<String, Limit>,
}

#[derive(Serialize, Deserialize)]
struct Limit {
    used_percentage: Option<f64>,
    resets_at: Option<i64>,
}

// Permission mode changes redraw the status line with the same sample. Anchor it
// to the reply itself so a late redraw in another session can't win either.
fn reply_time(input: &Value) -> Option<f64> {
    let session = input["session_id"].as_str()?;
    let path = Path::new(input["transcript_path"].as_str()?);
    if path.extension()? != "jsonl" || path.is_symlink() {
        return None;
    }
    // Claude 2.1.358 can append more than 64 KiB of metadata after a short answer.
    let (_, tail) = transcript::bounded_tail(path, 1024 * 1024)?;
    for line in tail.rsplit(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        let record: Value = serde_json::from_slice(line).ok()?;
        if record["type"] == "assistant"
            && record["isSidechain"] != true
            && record["sessionId"] == session
        {
            return transcript::timestamp(record["timestamp"].as_str()?);
        }
    }
    None
}

pub(crate) fn save() -> crate::Result<()> {
    let mut bytes = Vec::new();
    std::io::stdin().take(1 << 20).read_to_end(&mut bytes)?;
    let input: Value = serde_json::from_slice(&bytes)?;
    let Some(items) = input["rate_limits"].as_object() else {
        return Ok(());
    };
    let Some(at) = reply_time(&input) else {
        return Ok(());
    };
    let mut limits = BTreeMap::new();
    for (id, w) in items {
        if w.get("used_percentage").is_some() || w.get("resets_at").is_some() {
            limits.insert(
                id.clone(),
                Limit {
                    used_percentage: percent(&w["used_percentage"]),
                    resets_at: w["resets_at"].as_i64(),
                },
            );
        }
    }
    if limits.is_empty() {
        return Ok(());
    }
    let dir = prepare()?;
    let lock = fs::File::open(&dir)?;
    lock.lock()?;
    if !matches!(cached::<Snapshot>(CACHE),Ok(Some(old)) if old.at >= at) {
        crate::state::write(&dir.join(CACHE), &json!(Snapshot { at, limits }))?;
    }
    Ok(())
}

pub(super) fn read() -> Sample {
    let Some(snapshot) = cached::<Snapshot>(CACHE).map_err(|_| ())? else {
        return Ok(vec![]);
    };
    Ok(snapshot
        .limits
        .into_iter()
        .map(|(id, w)| Window {
            minutes: match id.as_str() {
                "five_hour" => Some(300),
                "seven_day" => Some(10080),
                _ => None,
            },
            id,
            group: None,
            used_percent: w.used_percentage,
            resets_at: w.resets_at,
            at: snapshot.at,
        })
        .collect())
}
