//! Agent adapters: one file per agent kind, registered in `ADAPTERS`. Shared code asks the
//! registry and never names a kind itself. The structure follows the Python corral
//! (`src/corral/agents/` at `6923da1`); the behaviour moved here in R3 from Saddle
//! `crates/corral-core/src/hooks.rs` and `events/raw.rs` at commit `a31dea2`.
//!
//! To add an agent: write `<kind>.rs` with a type implementing `Adapter`, and add it to
//! `ADAPTERS`. A file the adapter writes into the agent's state directory must also be listed in
//! `state::FILES` (names and cleanup depend on it; the tests check this).
//!
//! Hooks only apply to the agent corral starts: they are passed as start-up arguments or
//! loaded from the agent's state directory. An agent that cannot load hooks for one run declares
//! a `Global` file instead, which `corral integration install` writes only with the user's
//! consent; that file must do nothing unless `CORRAL_KIND` names its agent.
//!
//! An agent whose hooks cannot report that it waits for the user can say how its terminal shows
//! it: by its title, or by screen rules, for which its pen keeps a screen (`screen.rs`).
use crate::Result;
use crate::screen::Rule;
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    fs::OpenOptions,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

mod agy;
mod amp;
mod canter;
mod claude;
mod codex;
mod kimi;
mod omp;
mod pi;
pub(crate) mod quota;
mod transcript;

/// Registration order is the order `integration status` lists agents in.
static ADAPTERS: &[&dyn Adapter] = &[
    &claude::Claude,
    &codex::Codex,
    &pi::Pi,
    &omp::Omp,
    &amp::Amp,
    &agy::Agy,
    &kimi::Kimi,
    &canter::Canter,
];

/// Agent directory, expected main session and input text. Called off the pen loop.
pub(crate) type SteerApi = fn(&Path, &str, &str) -> Result<Value>;
/// Agent directory, expected main session, current request and answer. Runs off the pen loop.
pub(crate) type AnswerApi = fn(&Path, &str, &Value, &Value) -> Result<Value>;

/// Comparison only. Each side returns the changed text, or None to keep the original.
pub(crate) struct PromptFormat {
    pub sent: fn(&str) -> Option<String>,
    pub received: fn(&str) -> Option<&str>,
    pub fills_empty_prompt: bool,
}

impl PromptFormat {
    const EXPAND_TABS: Self = Self {
        sent: |s| s.contains('\t').then(|| s.replace('\t', "    ")),
        received: |_| None,
        fills_empty_prompt: false,
    };
}

pub(crate) trait Adapter: Sync {
    /// The program's file name that selects this adapter; also recorded as the agent's `kind`.
    fn kind(&self) -> &'static str;
    fn validate_args(&self, _args: &[String]) -> Result<()> {
        Ok(())
    }
    fn unsupported(&self) -> &'static [&'static str] {
        &[]
    }
    fn watcher(&self) -> Option<&'static dyn crate::pen::watcher::Watcher> {
        None
    }
    /// Arguments placed right after the program to connect corral's hooks for this run.
    fn hook_args(&self, launch: &Launch) -> Result<Vec<String>>;
    /// Steps the pen follows to stop the agent (it always ends with SIGKILL).
    fn quit_steps(&self) -> Value;
    /// Keep tracking this agent's actual descendants when they use separate process groups.
    fn stop_descendants(&self) -> bool {
        false
    }
    /// Which of corral's skill places (`skills::TARGETS`) this agent reads skills from.
    fn skill_targets(&self) -> &'static [&'static str] {
        &[]
    }
    /// Whether `corral start --prompt` can pass a first prompt on the command line.
    fn prompt(&self) -> bool {
        true
    }
    /// Submit ordinary input during a running task, with confirmable input events.
    fn steer_key(&self) -> Option<&'static [u8]> {
        None
    }
    /// Deliver working input through a public API, returning an acceptance receipt.
    fn steer_api(&self) -> Option<SteerApi> {
        None
    }
    fn answer_api(&self) -> Option<AnswerApi> {
        None
    }
    fn transcript(&self) -> Option<crate::transcript::Reader> {
        None
    }
    /// No path in the snapshot. None means the first record has yet to be written.
    fn locate_transcript(&self, _dir: &Path, _snap: &Value) -> std::io::Result<Option<PathBuf>> {
        Err(std::io::Error::other("missing transcript path"))
    }
    fn prompt_format(&self) -> Option<PromptFormat> {
        None
    }
    /// The agent may handle this text locally without reporting an input event.
    fn input_event_optional(&self, _text: &str, _steer: bool) -> bool {
        false
    }
    /// Send the first prompt through the PTY once the editor is ready, instead of argv.
    fn prompt_via_terminal(&self) -> bool {
        false
    }
    /// An input editor that is ready even before the first session exists.
    fn input_ready(&self, _screen: &str) -> bool {
        false
    }
    /// The arguments that pass the first prompt, after the user's own: by default after `--`, so
    /// options taking several values cannot swallow it and it may start with `-`.
    fn prompt_args(&self, prompt: &str) -> Vec<String> {
        vec!["--".into(), prompt.into()]
    }
    /// The events to record for `event` of a hook installed globally (`__hook <kind>:<event>`),
    /// given the hook's input; `hooks` adds the fields every event has.
    fn hook(&self, _event: &str, _input: &Value) -> Vec<Value> {
        vec![]
    }
    fn hook_output(&self) -> &'static str {
        "{}\n"
    }
    /// Whether the terminal title says the agent waits for the user while its hooks say it works or
    /// is idle; for agents whose hooks cannot report that.
    fn title_blocked(&self, _title: &str) -> bool {
        false
    }
    /// What on the screen shows the agent waits for the user, for agents whose hooks cannot report
    /// that. The pen keeps a screen only for an agent with rules.
    fn screen_rules(&self) -> &'static [Rule] {
        &[]
    }
    /// An explicit on-screen interruption that survives redraws and late tool completions.
    fn screen_interrupt(&self) -> Option<fn(&str) -> bool> {
        None
    }
    /// The file this agent needs in its global config to report to corral, if any.
    fn global(&self) -> Option<Global> {
        None
    }
    /// Whether a session that reports before any session start becomes the main one: agy can
    /// lose its session start when it sends the first prompt before its hooks are attached (R13).
    fn adopts_session(&self) -> bool {
        false
    }
    /// Keep the path until the next SessionStart. Child hooks may share the main session id.
    fn keep_first_transcript(&self) -> bool {
        false
    }
    /// Older helpers could report a child failure after the main turn had already ended.
    fn ignore_stop_failure(&self, _snapshot: &Value) -> bool {
        false
    }
    /// An explicit interruption in the current turn's transcript, when hooks cannot report it.
    fn transcript_interrupt(&self, _snapshot: &Value) -> Option<f64> {
        None
    }
    /// A terminal error for which no stop hook runs. History also needs this transition.
    fn transcript_failure(&self, _snapshot: &Value) -> Option<Value> {
        None
    }
    /// Authoritative lifecycle evidence from the main transcript for agents with ambiguous hooks.
    fn transcript_events(&self, _snapshot: &mut Value) -> Vec<Value> {
        vec![]
    }
    /// The list of directories the agent trusts, for an agent that trusts only the directories
    /// listed there, not what lies under them (R13).
    fn trust(&self) -> Option<Trust> {
        None
    }
    /// The agent's hook writes version 2 raw events (`"adapter": kind`) for `events::raw`.
    fn raw_events(&self) -> bool {
        false
    }
    /// A raw event to drop before it touches any state.
    fn raw_ignored(&self, _event: &Value) -> bool {
        false
    }
    /// A started tool that asks the user a question, so the agent waits for an answer.
    fn raw_asks(&self, _tool: &Value) -> bool {
        false
    }
    /// Whether `session_shutdown` with this reason ends the session.
    fn raw_shutdown_ends(&self, _reason: &Value) -> bool {
        true
    }
}

/// A hook file, or a directory of them, installed into an agent's own config directory, because
/// the agent cannot load hooks for a single run.
pub(crate) struct Global {
    /// The agent's config directory, given HOME. corral leaves its files alone if anything from a
    /// file up to this directory is a symbolic link.
    pub dir: fn(&Path) -> PathBuf,
    /// What corral installs inside `dir`: one file, or a directory holding only `files`.
    pub path: &'static str,
    /// Each file's path inside `path` (empty when `path` is the file) and what corral writes there;
    /// every file names its version as `CORRAL_INTEGRATION = <n>`. Installed in this order.
    pub files: &'static [(&'static str, &'static str)],
    /// Whether the agent has the installed hooks switched on, given HOME, when it says so.
    pub enabled: Option<fn(&Path) -> Option<bool>>,
    /// The files run `__hook <kind>:<event>` through `$CORRAL_HELPER`, which the pen then sets.
    pub helper: bool,
    /// A shared file: exact opening/closing markers enclosing the single file's body.
    /// Without this, the existing whole-file/directory ownership rules apply.
    pub block: Option<(&'static str, &'static str)>,
}

/// Where an agent keeps the directories it trusts: a JSON object file, given HOME, and its field
/// that lists them as strings.
pub(crate) struct Trust {
    pub file: fn(&Path) -> PathBuf,
    pub key: &'static str,
}

/// What an adapter needs to build its hook arguments.
pub(crate) struct Launch<'a> {
    helper: String,
    dir: &'a Path,
    args: &'a [String],
    cwd: &'a Path,
    env: &'a BTreeMap<String, String>,
}
impl Launch<'_> {
    /// Shell command that records `event` through the namespace's stable helper entry.
    pub fn hook_command(&self, event: &str) -> String {
        format!("{} __hook {event}", self.helper)
    }
    /// Writes a hook file into the agent's state directory and returns its path.
    pub fn hook_file(&self, name: &str, body: &str) -> Result<String> {
        let path = self.dir.join(name);
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)?;
        f.write_all(body.as_bytes())?;
        Ok(path.to_string_lossy().into_owned())
    }
}

pub fn find(kind: &str) -> Option<&'static dyn Adapter> {
    ADAPTERS.iter().copied().find(|a| a.kind() == kind)
}
pub fn all() -> impl Iterator<Item = &'static dyn Adapter> {
    ADAPTERS.iter().copied()
}
/// The agent kind of a program: its file name.
pub fn kind(program: &str) -> Cow<'_, str> {
    Path::new(program)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
}
/// Whether the pen keeps a screen for this kind.
pub fn reads_screen(kind: &str) -> bool {
    find(kind).is_some_and(|a| !a.screen_rules().is_empty())
}
/// Whether the agent waits for the user although its hooks say it works or is idle (`state`),
/// going by its terminal title and, from pens that keep one, its screen.
pub fn waits_on_terminal(a: &dyn Adapter, state: &str, title: &str, screen: Option<&str>) -> bool {
    matches!(state, "working" | "idle")
        && (a.title_blocked(title)
            || screen.is_some_and(|s| crate::screen::matches(a.screen_rules(), s)))
}
pub fn adopts_session(kind: &str) -> bool {
    find(kind).is_some_and(|a| a.adopts_session())
}
pub fn known(kind: &str) -> bool {
    find(kind).is_some()
}
pub(crate) fn check_supported(kind: &str, operation: &str) -> Result<()> {
    let capability = if operation == "resume" {
        "pause"
    } else {
        operation
    };
    if find(kind).is_some_and(|a| a.unsupported().contains(&capability)) {
        return Err(crate::Error::new(
            1,
            "unsupported_kind",
            format!("{kind} does not support {operation}"),
        ));
    }
    Ok(())
}
/// Extra environment for an agent whose hooks are a global file: they act only when
/// `CORRAL_KIND` names their agent and the agent's parent is the pen `CORRAL_PEN_PID` (an agent
/// started inside it inherits the rest), and report the agent's directory as `CORRAL_CWD`; files
/// that record through corral run `CORRAL_HELPER`. Called in the pen.
pub fn env(program: &str, cwd: &str) -> Vec<(String, String)> {
    let Some((a, g)) = find(&kind(program)).and_then(|a| Some((a, a.global()?))) else {
        return vec![];
    };
    let mut env = vec![
        ("CORRAL_KIND".into(), a.kind().into()),
        ("CORRAL_CWD".into(), cwd.into()),
        ("CORRAL_PEN_PID".into(), std::process::id().to_string()),
    ];
    if g.helper {
        env.push(("CORRAL_HELPER".into(), helper()));
    }
    env
}
/// The program a global hook file runs: the namespace's helper when it is this corral, so the
/// agent's hooks follow `corral upgrade` like the others; otherwise this corral itself, since
/// a working helper left by an older corral may not know the hook.
fn helper() -> String {
    let exe = crate::executable().ok();
    let link = std::path::absolute(crate::state::home())
        .map(|h| h.join(".runtime/helper"))
        .ok();
    let resolved = |p: &Option<PathBuf>| p.as_ref().and_then(|p| std::fs::canonicalize(p).ok());
    let chosen = if resolved(&link).is_some() && resolved(&link) == resolved(&exe) {
        link
    } else {
        exe
    };
    chosen
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}
pub fn quit_steps(kind: &str) -> Value {
    match find(kind) {
        Some(a) => a.quit_steps(),
        // An unknown program: hang up, then terminate.
        None => json!([{"signal":"HUP","wait":3},{"signal":"TERM","wait":3}]),
    }
}
/// The command line the pen starts: the program, its hook arguments, the user's arguments and
/// the first prompt.
pub fn argv(
    argv: &[String],
    dir: &Path,
    prompt: Option<&str>,
    helper: &Path,
    cwd: &Path,
    env: &BTreeMap<String, String>,
) -> Result<Vec<String>> {
    let mut out = vec![argv[0].clone()];
    let helper = shell_words::quote(
        helper
            .to_str()
            .ok_or_else(|| crate::Error::new(1, "error", "non UTF-8 helper path"))?,
    )
    .into_owned();
    if let Some(adapter) = find(&kind(&argv[0])) {
        adapter.validate_args(&argv[1..])?;
        out.extend(adapter.hook_args(&Launch {
            helper,
            dir,
            args: &argv[1..],
            cwd,
            env,
        })?);
    }
    out.extend_from_slice(&argv[1..]);
    if let Some(p) = prompt {
        match find(&kind(&argv[0])) {
            Some(a) if a.prompt_via_terminal() => {}
            Some(a) => out.extend(a.prompt_args(p)),
            None => out.extend(["--".into(), p.into()]),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_unique_and_files_written_are_internal() {
        let dir = tempfile::tempdir().unwrap();
        let launch = Launch {
            helper: "helper".into(),
            dir: dir.path(),
            args: &[],
            cwd: dir.path(),
            env: &BTreeMap::new(),
        };
        let mut kinds = Vec::new();
        for a in all() {
            assert!(!kinds.contains(&a.kind()), "{} registered twice", a.kind());
            kinds.push(a.kind());
            for t in a.skill_targets() {
                assert!(
                    crate::skills::TARGETS.contains(t),
                    "{}: unknown skill target {t}",
                    a.kind()
                );
            }
            a.hook_args(&launch).unwrap();
        }
        for entry in std::fs::read_dir(dir.path()).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            assert!(
                crate::state::FILES.contains(&name.as_str()),
                "{name} is missing from state::FILES"
            );
        }
    }

    #[test]
    fn the_terminal_turns_working_or_idle_into_blocked_only_where_the_adapter_says_so() {
        struct Screened;
        impl Adapter for Screened {
            fn kind(&self) -> &'static str {
                "screened"
            }
            fn hook_args(&self, _launch: &Launch) -> Result<Vec<String>> {
                Ok(vec![])
            }
            fn quit_steps(&self) -> Value {
                json!([])
            }
            fn screen_rules(&self) -> &'static [Rule] {
                &[Rule {
                    rows: 1,
                    all: &["Allow?"],
                    none: &[],
                }]
            }
        }
        let asking = Some("work\nAllow?");
        for state in ["working", "idle"] {
            assert!(waits_on_terminal(&Screened, state, "", asking));
            assert!(!waits_on_terminal(
                &Screened,
                state,
                "",
                Some("Allow?\nwork")
            ));
            // A pen without a screen.
            assert!(!waits_on_terminal(&Screened, state, "", None));
        }
        for state in ["blocked", "starting", "unknown", "stopped"] {
            assert!(!waits_on_terminal(&Screened, state, "", asking));
        }
        // agy and kimi read their screens; only amp its title.
        for a in all() {
            assert_eq!(
                reads_screen(a.kind()),
                matches!(a.kind(), "agy" | "kimi"),
                "{}",
                a.kind()
            );
            assert!(!waits_on_terminal(a, "working", "", asking), "{}", a.kind());
            assert_eq!(
                waits_on_terminal(a, "working", "◆ Input needed: x", None),
                a.kind() == "amp"
            );
        }
        assert!(!reads_screen("unknown-program"));
    }
}
