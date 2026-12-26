//! Recent state transitions, shared by the live query and pre-cleanup archives.
use crate::{Result, agents, events, state};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, os::unix::fs::DirBuilderExt, path::Path};

pub(crate) const DIRECTORY: &str = ".history";
pub(crate) const WINDOW: f64 = 24.0 * 60.0 * 60.0;

fn record(name: &str, dir: &Path, cleaning: bool) -> Option<Value> {
    let meta = state::read(dir.join("meta.json"));
    let instance = meta["instance"].as_str()?;
    if instance.is_empty() || instance.contains('/') || meta.get("proto").is_some_and(|p| p != 1) {
        return None;
    }
    let started = meta["started"].as_f64()?;
    let kind = meta["kind"].as_str()?;
    let cwd = Path::new(meta["cwd"].as_str()?);
    // ls can already omit a stopped agent while stop still holds stop.lock.
    // Read its exit directly, without taking that lock or cleaning the directory.
    let stopped = cleaning
        || match state::listing_status(name) {
            Ok(st) if st["ok"] == true => {
                if st["instance"] != instance {
                    return None;
                }
                false
            }
            Err(e) if e.code == 9 => return None,
            _ => {
                let lock = dir.join("lock");
                dir.join("exit.json").is_file()
                    || state::lock(&lock, false).ok()?.is_some()
                    || !lock.exists()
            }
        };
    // The pen may have written its exit while the status request was in flight.
    let exit = state::read(dir.join("exit.json"));
    let mut ended = exit["t"].as_f64().filter(|_| exit["instance"] == instance);
    let estimated = stopped && ended.is_none();
    let mut cursor = if agents::known(kind) {
        let cache = !stopped && ended.is_none();
        events::snapshot(dir, instance, cwd, agents::adopts_session(kind), cache).ok()?
    } else {
        json!({"segments":[[null,"unknown",null]]})
    };
    if estimated {
        ended = Some(
            cursor["last_event_t"]
                .as_f64()
                .unwrap_or(started)
                .max(cursor["last_record_t"].as_f64().unwrap_or(started)),
        );
    }

    // Only copy the transition fields. The rest of the cursor may contain conversation text.
    let mut segments = cursor["segments"].take();
    let mut end = ended;
    for segment in segments.as_array_mut()?.iter_mut().rev() {
        let start = segment[0].as_f64().unwrap_or(started).max(started);
        let start = end.map_or(start, |t| start.min(t));
        *segment = json!({"start":start,"state":segment[1],"event":segment[2],"end":end});
        end = Some(start);
    }
    let mut run = json!({"name":name,"instance":instance,"kind":kind,"cwd":cwd,"started":started,
        "started_by":meta["started_by"],"labels":state::labels(dir, &meta["instance"]),
        "ended":ended,"ended_estimated":estimated});
    run["segments"] = segments;
    Some(run)
}

fn archives(dir: &Path, oldest: f64, mut visit: impl FnMut(String, Value)) {
    if dir.is_symlink() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "json")
            || !entry.file_type().is_ok_and(|t| t.is_file())
        {
            continue;
        }
        let run = state::read(&path);
        let (Some(id), Some(ended)) = (run["instance"].as_str(), run["ended"].as_f64()) else {
            continue;
        };
        if path.file_stem().is_none_or(|stem| stem != id) {
            continue;
        }
        if ended <= oldest {
            let _ = fs::remove_file(path);
        } else {
            visit(id.to_owned(), run);
        }
    }
}

/// Called with the existing name lock held. No archive error may prevent cleanup.
pub(crate) fn archive(name: &str, dir: &Path) {
    let Some(run) = record(name, dir, true) else {
        return;
    };
    let root = state::home().join(DIRECTORY);
    let oldest = crate::now() - WINDOW;
    archives(&root, oldest, |_, _| {});
    if run["ended"].as_f64().is_none_or(|t| t <= oldest) || root.is_symlink() {
        return;
    }
    let _ = fs::DirBuilder::new().mode(0o700).create(&root);
    let instance = run["instance"].as_str().unwrap();
    let _ = state::write(&root.join(format!("{instance}.json")), &run);
}

pub(crate) fn query(since: f64) -> Result<Value> {
    let now = crate::now();
    let oldest = now - WINDOW;
    let since = since.max(oldest);
    let mut runs = BTreeMap::new();
    for name in state::names()? {
        let dir = state::dir(&name)?;
        if let Some(run) = record(&name, &dir, false) {
            runs.insert(run["instance"].as_str().unwrap().to_owned(), run);
        }
    }
    // Both cleanup paths publish before removing anything. Scan archives last
    // so a concurrent cleanup cannot lose a run or leave a stale live duplicate.
    archives(&state::home().join(DIRECTORY), oldest, |id, run| {
        runs.insert(id, run);
    });
    let mut result = json!({"ok":true,"now":now,"oldest":oldest});
    result["agents"] = Value::Array(
        runs.into_values()
            .filter_map(|mut run| {
                let segments = run["segments"].as_array_mut()?;
                segments.retain(|s| s["end"].as_f64().unwrap_or(now) > since);
                (!segments.is_empty()).then_some(run)
            })
            .collect(),
    );
    Ok(result)
}
