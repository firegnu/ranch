//! Claude Code. From Saddle `crates/corral-core/src/hooks.rs` at commit `a31dea2` (split per agent
//! in R3); comments from the Python corral `src/corral/agents/claude.py`.
use super::{Adapter, Launch, PromptFormat};
use crate::Result;
use serde_json::{Value, json};
use std::{path::PathBuf, process::Command};

mod transcript;

// A linked worktree and its main checkout share the latter's local settings.
// Outside a repo Claude starts at cwd. An unresolved Git marker is ambiguous.
fn project_root(launch: &Launch) -> Option<PathBuf> {
    let cwd = launch.cwd.canonicalize().ok()?;
    for dir in cwd.ancestors() {
        if !dir.join(".git").try_exists().ok()? {
            continue;
        }
        let out = Command::new("git")
            .env_clear()
            .env("HOME", launch.env.get("HOME")?)
            .env("PATH", launch.env.get("PATH")?)
            .current_dir(&cwd)
            .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
            .output()
            .ok()?;
        let mut git = PathBuf::from(std::str::from_utf8(&out.stdout).ok()?.strip_suffix('\n')?);
        if !out.status.success() || !git.is_absolute() || git.file_name()? != ".git" {
            return None;
        }
        git.pop();
        // Claude does not inherit local settings from a repo rooted at HOME.
        if git != cwd && git == PathBuf::from(launch.env.get("HOME")?).canonicalize().ok()? {
            break;
        }
        return Some(git);
    }
    Some(launch.cwd.to_owned())
}

fn status_line(launch: &Launch) -> Option<String> {
    // Claude 2.1.358 uses only the last --settings. Leave explicit overrides alone.
    if launch.args.iter().any(|a| {
        matches!(
            a.split('=').next(),
            Some("--settings" | "--setting-sources")
        )
    }) {
        return None;
    }
    let project = launch.cwd.join(".claude");
    let main = project_root(launch)?.join(".claude");
    let user = match launch
        .env
        .get("CLAUDE_CONFIG_DIR")
        .filter(|s| !s.is_empty())
    {
        Some(path) => launch.cwd.join(path),
        None => launch.cwd.join(launch.env.get("HOME")?).join(".claude"),
    };
    let local = (main != project).then(|| main.join("settings.local.json"));
    for path in local.into_iter().chain([
        project.join("settings.local.json"),
        project.join("settings.json"),
        user.join("settings.json"),
    ]) {
        let Some(settings) = super::quota::read_json::<Value>(&path, 0).ok()? else {
            continue;
        };
        let Some(line) = settings.get("statusLine") else {
            continue;
        };
        let original = line["command"].as_str().filter(|s| !s.trim().is_empty())?;
        let exe = crate::executable().ok()?;
        let supervisor = shell_words::quote(exe.to_str()?);
        // A sentinel keeps trailing newlines through command substitution. The helper
        // runs under a deadline. Redirect the entire background pipeline, including
        // its writer, so only the user's command holds the status line open.
        return Some(format!(
            r#"__corral_input=$(/bin/cat; printf .)
(printf '%s' "${{__corral_input%.}}" | {supervisor} __quota-run {}) </dev/null >/dev/null 2>&1 &
printf '%s' "${{__corral_input%.}}" | (
{original}
)"#,
            launch.helper
        ));
    }
    None
}

fn interrupted(text: &str) -> bool {
    matches!(
        text,
        "[Request interrupted by user]" | "[Request interrupted by user for tool use]"
    )
}

pub struct Claude;
impl Adapter for Claude {
    fn kind(&self) -> &'static str {
        "claude"
    }
    fn steer_key(&self) -> Option<&'static [u8]> {
        Some(b"\r")
    }
    fn transcript(&self) -> Option<crate::transcript::Reader> {
        Some(transcript::read)
    }
    fn prompt_format(&self) -> Option<PromptFormat> {
        Some(PromptFormat {
            sent: |s| s.contains('\t').then(|| s.replace('\t', "    ")),
            received: transcript::whole_paste,
            fills_empty_prompt: false,
        })
    }
    /// Hooks go in through `--settings` and apply together with those in the user's own settings.
    fn hook_args(&self, launch: &Launch) -> Result<Vec<String>> {
        let mut hooks = json!({});
        for ev in [
            "SessionStart",
            "UserPromptSubmit",
            "PreToolUse",
            "PostToolUse",
            "PermissionRequest",
            "Notification",
            "Stop",
            "StopFailure",
            "SessionEnd",
        ] {
            let mut h = json!({"hooks":[{"type":"command","command":launch.hook_command(ev),"timeout":10}]});
            if ["PreToolUse", "PostToolUse", "PermissionRequest"].contains(&ev) {
                h["matcher"] = json!("*")
            }
            hooks[ev] = json!([h]);
        }
        let mut settings = json!({"hooks":hooks});
        if let Some(command) = status_line(launch) {
            settings["statusLine"] = json!({"type":"command","command":command});
        }
        Ok(vec!["--settings".into(), settings.to_string()])
    }
    /// Measured: exits normally about a second after SIGHUP.
    fn quit_steps(&self) -> Value {
        json!([{"signal":"HUP","wait":5},{"signal":"TERM","wait":3}])
    }
    fn skill_targets(&self) -> &'static [&'static str] {
        &["claude"]
    }
    fn ignore_stop_failure(&self, snapshot: &Value) -> bool {
        snapshot["state"] == "idle" && snapshot["turn_open"] == false
    }
    fn transcript_interrupt(&self, snapshot: &Value) -> Option<f64> {
        let input_t = snapshot["turn_started"].as_f64()?;
        let (_, tail) = super::transcript::tail(snapshot)?;
        for line in tail.rsplit(|b| *b == b'\n') {
            let record: Value = serde_json::from_slice(line).ok()?;
            match record["type"].as_str()? {
                "assistant" => return None,
                "user" => {
                    if record["sessionId"] != snapshot["main_session"]
                        || record["isSidechain"] == true
                    {
                        return None;
                    }
                    let content = &record["message"]["content"];
                    let text = content.as_str().or_else(|| {
                        let blocks = content.as_array()?;
                        (blocks.len() == 1 && blocks[0]["type"] == "text")
                            .then(|| blocks[0]["text"].as_str())
                            .flatten()
                    })?;
                    if !interrupted(text) {
                        return None;
                    }
                    let t = super::transcript::timestamp(record["timestamp"].as_str()?)?;
                    return (t > input_t).then_some(t);
                }
                _ => {}
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_requires_a_current_explicit_marker_in_the_bounded_tail() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("transcript.jsonl");
        let mut snapshot =
            json!({"main_session":"main", "turn_started":1704067200.0, "transcript_path":path});
        let marker = json!({"type":"user", "sessionId":"main", "timestamp":"2024-01-01T00:00:01.000Z", "message":{"content":[{"type":"text", "text":"[Request interrupted by user]"}]}});
        let write = |records: &[Value]| {
            std::fs::write(
                &path,
                records.iter().map(|r| format!("{r}\n")).collect::<String>(),
            )
            .unwrap();
        };
        write(std::slice::from_ref(&marker));
        assert_eq!(Claude.transcript_interrupt(&snapshot), Some(1704067201.0));
        for input_t in [1704067201.0, 1704067201.0001, 1704067202.0] {
            snapshot["turn_started"] = json!(input_t);
            assert_eq!(Claude.transcript_interrupt(&snapshot), None);
        }
        snapshot["turn_started"] = json!(1704067200.9999);
        assert_eq!(Claude.transcript_interrupt(&snapshot), Some(1704067201.0));
        for timestamp in [
            "unknown",
            "2024-02-30T00:00:01.000Z",
            "2024-01-01T00:00:01Z",
            "2024-01-01T00:00:01.000+00:00",
        ] {
            let mut record = marker.clone();
            record["timestamp"] = json!(timestamp);
            write(&[record]);
            assert_eq!(Claude.transcript_interrupt(&snapshot), None, "{timestamp}");
        }
        let mut next = marker.clone();
        next["message"]["content"] = json!("continue");
        write(&[marker.clone(), next]);
        assert_eq!(Claude.transcript_interrupt(&snapshot), None);
        write(&[marker.clone(), json!({"type":"assistant"})]);
        assert_eq!(Claude.transcript_interrupt(&snapshot), None);
        let mut wrong_session = marker.clone();
        wrong_session["sessionId"] = json!("subagent");
        write(&[wrong_session]);
        assert_eq!(Claude.transcript_interrupt(&snapshot), None);
        // A long older line may straddle the read boundary; only complete tail records count.
        std::fs::write(&path, format!("{}\n{marker}\n", "x".repeat(128 * 1024))).unwrap();
        assert_eq!(Claude.transcript_interrupt(&snapshot), Some(1704067201.0));
        std::fs::write(&path, format!("{marker}\n{}\n", "x".repeat(128 * 1024))).unwrap();
        assert_eq!(Claude.transcript_interrupt(&snapshot), None);
        std::fs::write(&path, format!("{marker}\n{{\"type\":")).unwrap();
        assert_eq!(Claude.transcript_interrupt(&snapshot), None);
    }
}
