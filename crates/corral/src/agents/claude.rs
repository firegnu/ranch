//! Claude Code. From Saddle `crates/corral-core/src/hooks.rs` at commit `a31dea2` (split per agent
//! in R3); comments from the Python corral `src/corral/agents/claude.py`.
use super::{Adapter, Launch};
use crate::Result;
use serde_json::{Value, json};

pub struct Claude;
impl Adapter for Claude {
    fn kind(&self) -> &'static str {
        "claude"
    }
    fn steer_key(&self) -> Option<&'static [u8]> {
        Some(b"\r")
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
        Ok(vec![
            "--settings".into(),
            json!({"hooks":hooks}).to_string(),
        ])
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
                    if !matches!(
                        text,
                        "[Request interrupted by user]"
                            | "[Request interrupted by user for tool use]"
                    ) {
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
