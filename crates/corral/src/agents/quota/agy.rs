use super::{Sample, Window, cached, prepare};
use crate::{agents::transcript, integration, state};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io,
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    time::Duration,
};

const CACHE: &str = "agy.json";
const INTERVAL: f64 = 600.0;

#[derive(Serialize, Deserialize)]
struct Cache {
    checked: f64,
    windows: Option<Vec<Window>>,
}

impl Cache {
    fn fresh(&self, now: f64) -> bool {
        (0.0..INTERVAL).contains(&(now - self.checked))
    }
}

fn spawn() -> io::Result<()> {
    let mut worker = Command::new(crate::executable()?);
    worker
        .arg("__quota-refresh")
        .env("CORRAL_HOME", std::path::absolute(state::home())?)
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        worker.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    worker.spawn()?;
    Ok(())
}

pub(super) fn read(now: f64) -> Sample {
    if integration::find("agy").is_none() {
        return Ok(vec![]);
    }
    let cache = cached::<Cache>(CACHE);
    if !matches!(&cache, Ok(Some(c)) if c.fresh(now)) {
        spawn().map_err(|_| ())?;
    }
    match cache {
        Ok(Some(c)) => c.windows.ok_or(()),
        Ok(None) => Ok(vec![]),
        Err(_) => Err(()),
    }
}

pub(crate) fn refresh() -> crate::Result<()> {
    let dir = prepare()?;
    let Some(_lock) = state::lock(&dir.join("agy.lock"), true)? else {
        return Ok(());
    };
    // Several simultaneous queries can have seen the same stale file.
    let previous = cached::<Cache>(CACHE).ok().flatten();
    if previous.as_ref().is_some_and(|p| p.fresh(crate::now())) {
        return Ok(());
    }
    let Some(program) = integration::find("agy") else {
        return Ok(());
    };
    let bytes = integration::output(
        Command::new(&program)
            .args(["usage", "--json"])
            .stdin(Stdio::null()),
        Duration::from_secs(15),
        1 << 20,
        true,
    );
    let checked = crate::now();
    let windows = bytes
        .and_then(|b| parse(&b, checked))
        .or_else(|| previous?.windows.filter(|w| !w.is_empty()));
    state::write(&dir.join(CACHE), &json!(Cache { checked, windows }))
}

fn parse(bytes: &[u8], at: f64) -> Option<Vec<Window>> {
    let body: Value = serde_json::from_slice(bytes).ok()?;
    let mut windows = Vec::new();
    for group in body["command"]["data"]["groups"].as_array()? {
        let name = group["name"].as_str()?;
        for bucket in group["buckets"].as_array()? {
            let fraction = bucket["remaining_fraction"]
                .as_f64()
                .filter(|f| (0.0..=1.0).contains(f));
            windows.push(Window {
                id: bucket["id"].as_str()?.into(),
                group: Some(name.into()),
                minutes: match bucket["window"].as_str() {
                    Some("weekly") => Some(10080),
                    Some(s) => s
                        .strip_suffix('h')
                        .and_then(|n| n.parse::<u64>().ok())
                        .filter(|&h| h > 0)
                        .and_then(|h| h.checked_mul(60)),
                    _ => None,
                },
                used_percent: fraction.map(|f| 100.0 - 100.0 * f),
                resets_at: bucket["reset_time"].as_str().and_then(reset),
                at,
            });
        }
    }
    Some(windows)
}

// Keep whole seconds, accepting optional fractional seconds and a UTC offset.
fn reset(text: &str) -> Option<i64> {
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
    Some(transcript::timestamp(&format!("{date}.000Z"))? as i64 - offset)
}
