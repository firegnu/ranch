//! Codex. From Saddle `crates/corral-core/src/hooks.rs` at commit `a31dea2` (split per agent in
//! R3); comments from the Python corral `src/corral/agents/codex.py`.
use super::{Adapter, Launch};
use crate::Result;
use serde_json::{Value, json};

mod transcript;

pub struct Codex;
impl Adapter for Codex {
    fn kind(&self) -> &'static str {
        "codex"
    }
    fn steer_key(&self) -> Option<&'static [u8]> {
        Some(b"\r")
    }
    /// Hooks go in through `-c`. `--dangerously-bypass-hook-trust` is required: without it Codex
    /// asks to review the hooks at start, and trusting them writes their hashes into the user's
    /// `config.toml`. Codex's `Interrupt` hook is the reason the shared reader knows that event.
    fn hook_args(&self, launch: &Launch) -> Result<Vec<String>> {
        let mut out = Vec::new();
        for ev in [
            "SessionStart",
            "UserPromptSubmit",
            "PreToolUse",
            "PostToolUse",
            "PermissionRequest",
            "Stop",
            "Interrupt",
        ] {
            // Codex cuts the Interrupt hook's timeout to 3 seconds and warns about larger values.
            let timeout = if ev == "Interrupt" { 3 } else { 10 };
            // A JSON string is also a valid TOML basic string.
            out.extend([
                "-c".into(),
                format!(
                    "hooks.{ev}=[{{hooks=[{{type=\"command\",command={},timeout={timeout}}}]}}]",
                    json!(launch.hook_command(ev))
                ),
            ]);
        }
        out.push("--dangerously-bypass-hook-trust".into());
        Ok(out)
    }
    /// Measured: ignores SIGHUP. Two Ctrl-C show "Shutting down..." and exit normally, but the
    /// wind-down is long, grows with the session (7.6 s fresh, 27.7 s after three turns) and prints
    /// nothing to judge by, so wait the longest step a pen allows (60 s) before terminating.
    fn quit_steps(&self) -> Value {
        json!([{"keys":"Aw==","wait":0.3},{"keys":"Aw==","wait":60},{"signal":"TERM","wait":3}])
    }
    fn skill_targets(&self) -> &'static [&'static str] {
        &["codex"]
    }
    fn keep_first_transcript(&self) -> bool {
        true
    }
    fn transcript(&self) -> Option<crate::transcript::Reader> {
        Some(transcript::read)
    }
    fn transcript_failure(&self, snapshot: &Value) -> Option<Value> {
        use std::io::{BufRead, BufReader, Read, Seek};

        // A child's approval may still be open after another tool hook or a main-turn error.
        if snapshot["turn_had_permission_request"] == true {
            return None;
        }
        let after = snapshot["turn_started"].as_f64()?;
        let (mut file, tail) = super::transcript::tail(snapshot)?;
        for line in tail.rsplit(|b| *b == b'\n') {
            let record: Value = serde_json::from_slice(line).ok()?;
            let payload = &record["payload"];
            match record["type"].as_str()? {
                "turn_context" | "response_item" => return None,
                "event_msg" => match payload["type"].as_str()? {
                    "task_complete" => {}
                    "task_started" | "turn_aborted" | "user_message" => return None,
                    "item_completed" if payload["item"]["type"] == "UserMessage" => return None,
                    _ => continue,
                },
                _ => continue,
            }
            let error = &payload["error"];
            let t = super::transcript::timestamp(record["timestamp"].as_str()?)?;
            if !error.is_object() || t <= after {
                return None;
            }
            // task_complete carries a turn id, not the session id. Verify session_meta
            // only for a candidate, even when it is far outside the tail.
            file.rewind().ok()?;
            let mut header = Vec::new();
            BufReader::new(file.take(1024 * 1024))
                .read_until(b'\n', &mut header)
                .ok()?;
            let meta: Value = serde_json::from_slice(&header).ok()?;
            let session = snapshot["main_session"].as_str()?;
            if meta["type"] != "session_meta"
                || meta["payload"]["id"] != session
                || meta["payload"]
                    .get("session_id")
                    .is_some_and(|id| id != session)
            {
                return None;
            }
            let failure = crate::failure::detail(&error["codex_error_info"], &error["message"]);
            return Some(json!({"ev":"StopFailure","t":t,"failure":failure}));
        }
        None
    }
}
