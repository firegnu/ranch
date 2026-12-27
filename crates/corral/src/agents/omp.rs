//! omp (Oh My Pi, a fork of pi). From Saddle `crates/corral-core/src/hooks.rs` and
//! `events/raw.rs` at commit `a31dea2` (split per agent in R3); comments from the Python corral
//! `src/corral/agents/omp.py`.
use super::{Adapter, Launch};
use crate::Result;
use serde_json::{Value, json};
use std::{
    fs::File,
    io,
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
};

mod transcript;

pub struct Omp;
impl Adapter for Omp {
    fn kind(&self) -> &'static str {
        "omp"
    }
    fn steer_key(&self) -> Option<&'static [u8]> {
        Some(b"\r")
    }
    /// Like pi, loads its collector with `--extension`. omp's events share pi's origin but differ
    /// (no `agent_settled`, different approval events, sub-sessions), so it has its own collector.
    fn hook_args(&self, launch: &Launch) -> Result<Vec<String>> {
        let path = launch.hook_file("hook_omp.ts", include_str!("../../resources/hook_omp.ts"))?;
        Ok(vec!["--extension".into(), path])
    }
    fn quit_steps(&self) -> Value {
        json!([{"signal":"HUP","wait":5},{"signal":"TERM","wait":3}])
    }
    /// omp reads Claude Code's and the Agent Skills locations, among others.
    fn skill_targets(&self) -> &'static [&'static str] {
        &["claude", "codex"]
    }
    fn raw_events(&self) -> bool {
        true
    }
    fn input_event_optional(&self, text: &str, steer: bool) -> bool {
        if steer {
            return false;
        }
        let text = text.trim_start();
        text.starts_with(['!', '/'])
            || text
                .strip_prefix("$$")
                .or_else(|| text.strip_prefix('$'))
                .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t', '\n']))
    }
    fn transcript(&self) -> Option<crate::transcript::Reader> {
        Some(transcript::read)
    }
    fn locate_transcript(&self, dir: &Path, snap: &Value) -> io::Result<Option<PathBuf>> {
        super::transcript::tree::locate(dir, snap, ".omp/agent/sessions", |e| {
            e["ev"] == "agent_end" && e["has_ui"] == true && e["event"]["willContinue"] != true
        })
    }
    fn transcript_check_start(&self, file: &File, end: u64) -> io::Result<u64> {
        // A rewrite can leave the tail intact. Only the fixed title is mutable in place.
        let mut title = [0; 256];
        if end >= 256 {
            file.read_exact_at(&mut title, 0)?;
            if title.iter().position(|&b| b == b'\n') == Some(255) {
                return Ok(256);
            }
        }
        Ok(0)
    }
    /// omp also reports its sub-sessions; only the main session, the one with a UI, is the agent's.
    fn raw_ignored(&self, event: &Value) -> bool {
        event["has_ui"] != true
    }
    /// omp's `ask` tool puts a question to the user.
    fn raw_asks(&self, tool: &Value) -> bool {
        tool == "ask"
    }
}
