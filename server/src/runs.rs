//! Start agents in headless mode and keep their events.
//!
//! One run is one agent process that handles one prompt. The process prints
//! JSON lines. A parser converts them to events. Each run keeps all of its
//! events, so a client can connect late or connect again.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::watch;

use crate::model::{Agent, Event, Kind, ModelInfo, RunState};
use crate::parse::Live;

const STOP_NONE: u8 = 0;
const STOP_INT: u8 = 1;
const STOP_TERM: u8 = 2;
const STOP_KILL: u8 = 3;

const SIGINT_GRACE: Duration = Duration::from_secs(2);
const SIGTERM_GRACE: Duration = Duration::from_secs(3);

/// What the agent can do without a person who approves it.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Read and plan only.
    Read,
    /// Edit files in the work directory.
    #[default]
    Edit,
    /// No sandbox and no approvals.
    Full,
}

#[derive(Clone, Debug, Serialize)]
pub struct RunInfo {
    pub id: u64,
    pub agent: Agent,
    pub session_id: Option<String>,
    pub cwd: String,
    pub prompt: String,
    pub state: RunState,
    #[serde(flatten)]
    pub model_info: Option<ModelInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Number of transcript events that the session had before this run.
    pub base: usize,
    pub started: u64,
}

pub struct Run {
    info: Mutex<RunInfo>,
    events: Mutex<Vec<Event>>,
    /// Sends a notification after each new event and at the end of the run.
    changed: watch::Sender<()>,
    pid: Mutex<Option<u32>>,
    stop_stage: AtomicU8,
}

impl Run {
    pub fn info(&self) -> RunInfo {
        self.info.lock().unwrap().clone()
    }

    pub fn event(&self, index: usize) -> Option<Event> {
        self.events.lock().unwrap().get(index).cloned()
    }

    pub fn finished(&self) -> bool {
        self.info.lock().unwrap().state != RunState::Running
    }

    fn stop_requested(&self) -> bool {
        self.stop_stage.load(Ordering::SeqCst) > STOP_NONE
    }

    fn stop_signal(&self) -> Option<libc::c_int> {
        match self.stop_stage.load(Ordering::SeqCst) {
            STOP_INT => Some(libc::SIGINT),
            STOP_TERM => Some(libc::SIGTERM),
            STOP_KILL => Some(libc::SIGKILL),
            _ => None,
        }
    }

    pub fn subscribe(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    fn push(&self, event: Event) {
        if let Event::Session { session_id } = &event {
            self.info.lock().unwrap().session_id = Some(session_id.clone());
        }
        if let Event::Model(model) = &event {
            let mut info = self.info.lock().unwrap();
            if let Some(previous) = &info.model_info
                && previous.model == model.model
            {
                // A streamed message may repeat the model but omit the init effort.
                if model.effort.is_none() || previous.effort == model.effort {
                    return;
                }
            }
            info.model_info = Some(model.clone());
        }
        self.events.lock().unwrap().push(event);
        self.changed.send_replace(());
    }

    fn finish(&self, state: RunState, detail: Option<String>) {
        self.info.lock().unwrap().detail = detail.clone();
        self.push(Event::Status { state, detail });
        self.info.lock().unwrap().state = state;
        self.changed.send_replace(());
    }

    /// Send a signal to the process group of the agent, if it still runs.
    fn signal(&self, signal: libc::c_int) {
        if let Some(pid) = *self.pid.lock().unwrap() {
            // SAFETY: `killpg` only sends a signal. The group ID is the PID of
            // a child that this process started with `process_group(0)`.
            unsafe { libc::killpg(pid as libc::pid_t, signal) };
        }
    }

    /// Interrupt the agent like Ctrl+C: SIGINT first, then SIGTERM and SIGKILL
    /// if it does not exit. Calling `stop` again escalates immediately.
    pub fn stop(self: &Arc<Self>) {
        self.stop_with_grace(SIGINT_GRACE, SIGTERM_GRACE);
    }

    fn stop_with_grace(self: &Arc<Self>, sigint_grace: Duration, sigterm_grace: Duration) {
        if self.finished() {
            return;
        }
        let prev = loop {
            let stage = self.stop_stage.load(Ordering::SeqCst);
            if stage >= STOP_KILL {
                break None;
            }
            if self
                .stop_stage
                .compare_exchange(stage, stage + 1, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                break Some(stage);
            }
        };
        match prev {
            Some(STOP_NONE) => {
                self.changed.send_replace(());
                self.signal(libc::SIGINT);
                let run = self.clone();
                tokio::spawn(async move {
                    if run.wait_or_timeout(sigint_grace).await {
                        return;
                    }
                    if run
                        .stop_stage
                        .compare_exchange(STOP_INT, STOP_TERM, Ordering::SeqCst, Ordering::SeqCst)
                        .is_ok()
                    {
                        run.signal(libc::SIGTERM);
                    }
                    if run.wait_or_timeout(sigterm_grace).await {
                        return;
                    }
                    if run.stop_stage.swap(STOP_KILL, Ordering::SeqCst) < STOP_KILL {
                        run.signal(libc::SIGKILL);
                    }
                });
            }
            Some(STOP_INT) => self.signal(libc::SIGTERM),
            Some(STOP_TERM) => self.signal(libc::SIGKILL),
            _ => {}
        }
    }

    async fn wait_or_timeout(&self, timeout: Duration) -> bool {
        let mut rx = self.subscribe();
        let wait_finished = async {
            while !self.finished() {
                if rx.changed().await.is_err() {
                    break;
                }
            }
        };
        tokio::select! {
            () = wait_finished => true,
            () = tokio::time::sleep(timeout) => self.finished(),
        }
    }
}

pub struct Start {
    pub agent: Agent,
    pub session_id: Option<String>,
    pub cwd: String,
    pub prompt: String,
    pub mode: Mode,
    pub base: usize,
}

/// Number of finished runs that the server keeps.
const MAX_FINISHED: usize = 50;

#[derive(Default)]
pub struct Runs {
    map: Mutex<HashMap<u64, Arc<Run>>>,
    next: AtomicU64,
}

impl Runs {
    pub fn get(&self, id: u64) -> Option<Arc<Run>> {
        self.map.lock().unwrap().get(&id).cloned()
    }

    /// All runs, newest first.
    pub fn list(&self) -> Vec<RunInfo> {
        let mut list: Vec<RunInfo> = self
            .map
            .lock()
            .unwrap()
            .values()
            .map(|r| r.info())
            .collect();
        list.sort_by_key(|r| std::cmp::Reverse(r.id));
        list
    }

    pub fn start(&self, start: Start) -> Result<RunInfo, String> {
        // Hold the lock until the run is in the map, so that two requests
        // cannot start the same session at the same time.
        let mut map = self.map.lock().unwrap();
        let busy = map.values().map(|r| r.info()).any(|r| {
            r.state == RunState::Running
                && r.agent == start.agent
                && r.session_id.is_some()
                && r.session_id == start.session_id
        });
        if busy {
            return Err("This session has a run in progress.".to_string());
        }

        let (program, args, prompt_on_stdin) = command(
            start.agent,
            start.session_id.as_deref(),
            start.mode,
            &start.prompt,
        );
        let child = spawn_child(&program, &args, &start.cwd, prompt_on_stdin)?;

        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        let run = Arc::new(Run {
            info: Mutex::new(RunInfo {
                id,
                agent: start.agent,
                session_id: start.session_id.clone(),
                cwd: start.cwd.clone(),
                prompt: start.prompt.clone(),
                state: RunState::Running,
                model_info: None,
                detail: None,
                base: start.base,
                started: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs()),
            }),
            events: Mutex::new(Vec::new()),
            changed: watch::Sender::new(()),
            pid: Mutex::new(child.id()),
            stop_stage: AtomicU8::new(STOP_NONE),
        });
        map.insert(id, run.clone());
        // Keep the newest finished runs only.
        let mut finished: Vec<u64> = map
            .iter()
            .filter(|(_, r)| r.finished())
            .map(|(id, _)| *id)
            .collect();
        finished.sort_unstable();
        for old in finished.iter().rev().skip(MAX_FINISHED) {
            map.remove(old);
        }
        drop(map);
        let info = run.info();

        // The agents do not print the prompt again, so add it here.
        let prefix = format!("r{id}:");
        run.push(Event::block(
            format!("{prefix}prompt"),
            Kind::User,
            &start.prompt,
            false,
        ));

        let prompt = start.prompt;
        let agent = start.agent;
        let session_id = start.session_id;
        let cwd = start.cwd;
        let mode = start.mode;
        tokio::spawn(async move {
            let mut child = child;
            let mut retried_fork = false;
            loop {
                let stdin = child.stdin.take();
                let stdout = child.stdout.take().expect("stdout is piped");
                let mut stderr = child.stderr.take().expect("stderr is piped");
                // Write and read at the same time. If not, a long prompt can
                // fill the pipe while the agent waits for a reader.
                if let Some(mut stdin) = stdin {
                    let prompt_bytes = prompt.clone().into_bytes();
                    tokio::spawn(async move {
                        let _ = stdin.write_all(&prompt_bytes).await;
                    });
                }
                let errors = tokio::spawn(async move {
                    let mut bytes = Vec::new();
                    let _ = stderr.read_to_end(&mut bytes).await;
                    String::from_utf8_lossy(&bytes).into_owned()
                });
                let mut parser = Live::new(agent, prefix.clone());
                let mut reader = BufReader::new(stdout);
                let mut line = Vec::new();
                let mut emitted = false;
                let mut stop_rx = run.subscribe();
                let status = {
                    let wait_child = child.wait();
                    tokio::pin!(wait_child);
                    let mut status = None;
                    // Read bytes, not text: one bad UTF-8 byte must not end the run.
                    loop {
                        if run.stop_requested() {
                            tokio::select! {
                                res = &mut wait_child => {
                                    status = Some(res);
                                    break;
                                }
                                read = reader.read_until(b'\n', &mut line) => {
                                    if !read.is_ok_and(|n| n > 0) {
                                        break;
                                    }
                                    for event in parser.feed(&line) {
                                        emitted = true;
                                        if matches!(event, Event::Session { .. }) {
                                            run.push(event);
                                        }
                                    }
                                    line.clear();
                                }
                            }
                        } else {
                            stop_rx.borrow_and_update();
                            if run.stop_requested() {
                                continue;
                            }
                            tokio::select! {
                                read = reader.read_until(b'\n', &mut line) => {
                                    if !read.is_ok_and(|n| n > 0) {
                                        break;
                                    }
                                    let stopping = run.stop_requested();
                                    for event in parser.feed(&line) {
                                        emitted = true;
                                        if !stopping || matches!(event, Event::Session { .. }) {
                                            run.push(event);
                                        }
                                    }
                                    line.clear();
                                }
                                _ = stop_rx.changed() => {}
                            }
                        }
                    }
                    match status {
                        Some(res) => res,
                        None => wait_child.await,
                    }
                };
                *run.pid.lock().unwrap() = None;
                if run.stop_requested() {
                    errors.abort();
                    run.finish(RunState::Stopped, None);
                    break;
                }
                let errors = errors.await.unwrap_or_default();
                if status.as_ref().is_ok_and(|s| s.success()) {
                    run.finish(RunState::Done, None);
                    break;
                }
                // Codex holds an exclusive writer lock on sessions open in another
                // process, so fall back to forking the session into a new thread.
                if !retried_fork
                    && !emitted
                    && agent == Agent::Codex
                    && session_id.is_some()
                    && errors.contains("already has an active writer")
                {
                    retried_fork = true;
                    let (program, args, prompt_on_stdin) =
                        command_with(agent, session_id.as_deref(), mode, &prompt, true);
                    match spawn_child(&program, &args, &cwd, prompt_on_stdin) {
                        Ok(next) => {
                            *run.pid.lock().unwrap() = next.id();
                            if let Some(sig) = run.stop_signal() {
                                run.signal(sig);
                            }
                            child = next;
                            continue;
                        }
                        Err(e) => {
                            run.finish(RunState::Error, Some(e));
                            break;
                        }
                    }
                }
                let code = status.map_or("unknown".to_string(), |s| s.to_string());
                run.finish(
                    RunState::Error,
                    Some(format!("{code}\n{}", last_chars(&errors, 2000))),
                );
                break;
            }
        });
        Ok(info)
    }
}

fn last_chars(s: &str, n: usize) -> &str {
    let start = s.char_indices().rev().nth(n - 1).map_or(0, |(i, _)| i);
    s[start..].trim()
}

/// The program, its arguments, and whether the prompt goes to stdin.
/// `SWITCHBOARD_<AGENT>_BIN` replaces the program name.
fn spawn_child(
    program: &str,
    args: &[String],
    cwd: &str,
    prompt_on_stdin: bool,
) -> Result<tokio::process::Child, String> {
    Command::new(program)
        .args(args)
        .current_dir(cwd)
        .stdin(if prompt_on_stdin {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Cannot start `{program}`: {e}"))
}

fn command(
    agent: Agent,
    session: Option<&str>,
    mode: Mode,
    prompt: &str,
) -> (String, Vec<String>, bool) {
    command_with(agent, session, mode, prompt, false)
}

fn command_with(
    agent: Agent,
    session: Option<&str>,
    mode: Mode,
    prompt: &str,
    fork: bool,
) -> (String, Vec<String>, bool) {
    let (name, var) = match agent {
        Agent::Claude => ("claude", "SWITCHBOARD_CLAUDE_BIN"),
        Agent::Codex => ("codex", "SWITCHBOARD_CODEX_BIN"),
        Agent::Agy => ("agy", "SWITCHBOARD_AGY_BIN"),
    };
    let program = std::env::var(var).unwrap_or_else(|_| name.to_string());
    let mut args: Vec<&str> = Vec::new();
    let print;
    match agent {
        Agent::Claude => {
            args.extend(["-p", "--output-format", "stream-json", "--verbose"]);
            args.extend(["--include-partial-messages", "--permission-mode"]);
            args.push(match mode {
                Mode::Read => "plan",
                Mode::Edit => "acceptEdits",
                Mode::Full => "bypassPermissions",
            });
            if let Some(id) = session {
                args.extend(["--resume", id]);
            }
        }
        Agent::Codex => {
            args.push("exec");
            if session.is_some() {
                args.push(if fork { "fork" } else { "resume" });
            }
            args.extend(["--json", "--skip-git-repo-check"]);
            match mode {
                Mode::Read => args.extend(["-c", "sandbox_mode=\"read-only\""]),
                Mode::Edit => args.extend(["-c", "sandbox_mode=\"workspace-write\""]),
                Mode::Full => args.push("--dangerously-bypass-approvals-and-sandbox"),
            }
            args.extend(session);
            args.push("-");
        }
        Agent::Agy => {
            print = format!("--print={prompt}");
            args.extend([print.as_str(), "--output-format", "stream-json"]);
            match mode {
                Mode::Read => args.extend(["--mode", "plan"]),
                Mode::Edit => args.extend(["--mode", "accept-edits"]),
                Mode::Full => args.push("--dangerously-skip-permissions"),
            }
            if let Some(id) = session {
                args.extend(["--conversation", id]);
            }
        }
    }
    (
        program,
        args.into_iter().map(str::to_string).collect(),
        agent != Agent::Agy,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_resume_commands() {
        let (_, args, stdin) = command(Agent::Codex, Some("abc"), Mode::Read, "hi");
        assert_eq!(
            args,
            [
                "exec",
                "resume",
                "--json",
                "--skip-git-repo-check",
                "-c",
                "sandbox_mode=\"read-only\"",
                "abc",
                "-"
            ]
        );
        assert!(stdin);
        let (_, args, stdin) = command(Agent::Agy, Some("abc"), Mode::Full, "-x");
        assert_eq!(
            args,
            [
                "--print=-x",
                "--output-format",
                "stream-json",
                "--dangerously-skip-permissions",
                "--conversation",
                "abc"
            ]
        );
        assert!(!stdin);
        let (_, args, _) = command(Agent::Claude, None, Mode::Edit, "hi");
        assert!(args.ends_with(&["--permission-mode".to_string(), "acceptEdits".to_string()]));
    }

    static CODEX_BIN_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[test]
    fn builds_codex_fork_command() {
        let (_, args, stdin) = command_with(Agent::Codex, Some("abc"), Mode::Edit, "hi", true);
        assert_eq!(
            args,
            [
                "exec",
                "fork",
                "--json",
                "--skip-git-repo-check",
                "-c",
                "sandbox_mode=\"workspace-write\"",
                "abc",
                "-"
            ]
        );
        assert!(stdin);
    }

    /// Run a fake agent that prints Codex events, and read all events of the run.
    #[tokio::test]
    async fn run_collects_events_until_exit() {
        let _guard = CODEX_BIN_LOCK.lock().await;
        let dir = std::env::temp_dir().join(format!("switchboard-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake-codex");
        std::fs::write(
            &script,
            "#!/bin/sh\ncat >/dev/null\n\
             echo '{\"type\":\"thread.started\",\"thread_id\":\"t1\",\"model\":\"test-model\",\"reasoning_effort\":\"high\"}'\n\
             echo '{\"type\":\"turn.started\",\"model\":\"test-model\"}'\n\
             echo '{\"type\":\"item.completed\",\"item\":{\"id\":\"item_0\",\"type\":\"agent_message\",\"text\":\"pong\"}}'\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        // SAFETY: serialized by CODEX_BIN_LOCK.
        unsafe { std::env::set_var("SWITCHBOARD_CODEX_BIN", &script) };

        let runs = Runs::default();
        let info = runs
            .start(Start {
                agent: Agent::Codex,
                session_id: None,
                cwd: dir.to_string_lossy().into_owned(),
                prompt: "ping".into(),
                mode: Mode::Read,
                base: 0,
            })
            .unwrap();
        let run = runs.get(info.id).unwrap();
        let mut rx = run.subscribe();
        while !run.finished() {
            rx.changed().await.unwrap();
        }
        let events: Vec<Event> = (0..).map_while(|i| run.event(i)).collect();
        assert_eq!(
            events,
            vec![
                Event::block("r1:prompt", Kind::User, "ping", false),
                Event::Session {
                    session_id: "t1".into()
                },
                Event::Model(ModelInfo {
                    model: "test-model".into(),
                    effort: Some("high".into()),
                }),
                Event::block("r1:item_0", Kind::Text, "pong", false),
                Event::Status {
                    state: RunState::Done,
                    detail: None
                },
            ]
        );
        assert_eq!(run.info().session_id.as_deref(), Some("t1"));
        let response = serde_json::to_value(run.info()).unwrap();
        assert_eq!(response["model"], "test-model");
        assert_eq!(response["effort"], "high");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn codex_forks_when_session_has_active_writer() {
        let _guard = CODEX_BIN_LOCK.lock().await;
        let dir =
            std::env::temp_dir().join(format!("switchboard-fork-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake-codex-lock");
        std::fs::write(
            &script,
            "#!/bin/sh\n\
             prompt=$(cat)\n\
             if [ \"$2\" = \"resume\" ]; then\n\
               echo 'Error: thread/resume: thread orig already has an active writer (code -32600)' >&2\n\
               exit 1\n\
             fi\n\
             if [ \"$2\" = \"fork\" ]; then\n\
               echo '{\"type\":\"thread.started\",\"thread_id\":\"forked-1\"}'\n\
               echo \"{\\\"type\\\":\\\"item.completed\\\",\\\"item\\\":{\\\"id\\\":\\\"item_0\\\",\\\"type\\\":\\\"agent_message\\\",\\\"text\\\":\\\"got:$prompt\\\"}}\"\n\
               exit 0\n\
             fi\n\
             exit 2\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        // SAFETY: serialized by CODEX_BIN_LOCK.
        unsafe { std::env::set_var("SWITCHBOARD_CODEX_BIN", &script) };

        let runs = Runs::default();
        let info = runs
            .start(Start {
                agent: Agent::Codex,
                session_id: Some("orig".into()),
                cwd: dir.to_string_lossy().into_owned(),
                prompt: "commit".into(),
                mode: Mode::Edit,
                base: 5,
            })
            .unwrap();
        let run = runs.get(info.id).unwrap();
        let mut rx = run.subscribe();
        while !run.finished() {
            rx.changed().await.unwrap();
        }
        let events: Vec<Event> = (0..).map_while(|i| run.event(i)).collect();
        assert_eq!(
            events,
            vec![
                Event::block("r1:prompt", Kind::User, "commit", false),
                Event::Session {
                    session_id: "forked-1".into()
                },
                Event::block("r1:item_0", Kind::Text, "got:commit", false),
                Event::Status {
                    state: RunState::Done,
                    detail: None
                },
            ]
        );
        assert_eq!(run.info().session_id.as_deref(), Some("forked-1"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn stop_sends_sigint_and_cancels_stream() {
        let _guard = CODEX_BIN_LOCK.lock().await;
        let dir =
            std::env::temp_dir().join(format!("switchboard-sigint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("got-sigint");
        let script = dir.join("fake-codex-sigint");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\ncat >/dev/null\n\
                 trap 'echo sigint > \"{marker}\"; echo \"{{\\\"type\\\":\\\"item.completed\\\",\\\"item\\\":{{\\\"id\\\":\\\"item_after\\\",\\\"type\\\":\\\"agent_message\\\",\\\"text\\\":\\\"should-not-stream\\\"}}}}\"; exit 130' INT\n\
                 echo '{{\"type\":\"thread.started\",\"thread_id\":\"t-int\"}}'\n\
                 sleep 10 &\n\
                 wait $!\n",
                marker = marker.display()
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        // SAFETY: serialized by CODEX_BIN_LOCK.
        unsafe { std::env::set_var("SWITCHBOARD_CODEX_BIN", &script) };

        let runs = Runs::default();
        let info = runs
            .start(Start {
                agent: Agent::Codex,
                session_id: None,
                cwd: dir.to_string_lossy().into_owned(),
                prompt: "ping".into(),
                mode: Mode::Read,
                base: 0,
            })
            .unwrap();
        let run = runs.get(info.id).unwrap();
        let mut rx = run.subscribe();
        while run.info().session_id.is_none() {
            rx.changed().await.unwrap();
        }
        run.stop();
        while !run.finished() {
            rx.changed().await.unwrap();
        }
        assert_eq!(run.info().state, RunState::Stopped);
        assert_eq!(std::fs::read_to_string(&marker).unwrap().trim(), "sigint");
        let events: Vec<Event> = (0..).map_while(|i| run.event(i)).collect();
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, Event::Block { id, .. } if id == "r1:item_after")),
            "content emitted after stop must not stream: {events:?}"
        );
        assert_eq!(
            events.last(),
            Some(&Event::Status {
                state: RunState::Stopped,
                detail: None
            })
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn stop_escalates_when_sigint_is_ignored() {
        let _guard = CODEX_BIN_LOCK.lock().await;
        let dir =
            std::env::temp_dir().join(format!("switchboard-escalate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake-codex-ignore-int");
        std::fs::write(
            &script,
            "#!/bin/sh\ncat >/dev/null\n\
             trap '' INT\n\
             echo '{\"type\":\"thread.started\",\"thread_id\":\"t-ign\"}'\n\
             sleep 10 &\n\
             wait $!\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        // SAFETY: serialized by CODEX_BIN_LOCK.
        unsafe { std::env::set_var("SWITCHBOARD_CODEX_BIN", &script) };

        let runs = Runs::default();
        let info = runs
            .start(Start {
                agent: Agent::Codex,
                session_id: None,
                cwd: dir.to_string_lossy().into_owned(),
                prompt: "ping".into(),
                mode: Mode::Read,
                base: 0,
            })
            .unwrap();
        let run = runs.get(info.id).unwrap();
        let mut rx = run.subscribe();
        while run.info().session_id.is_none() {
            rx.changed().await.unwrap();
        }
        run.stop_with_grace(Duration::from_millis(80), Duration::from_millis(80));
        tokio::time::timeout(Duration::from_secs(3), async {
            while !run.finished() {
                rx.changed().await.unwrap();
            }
        })
        .await
        .expect("run should terminate via escalation");
        assert_eq!(run.info().state, RunState::Stopped);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn second_stop_escalates_immediately() {
        let _guard = CODEX_BIN_LOCK.lock().await;
        let dir =
            std::env::temp_dir().join(format!("switchboard-force-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake-codex-force");
        std::fs::write(
            &script,
            "#!/bin/sh\ncat >/dev/null\n\
             trap '' INT\n\
             echo '{\"type\":\"thread.started\",\"thread_id\":\"t-force\"}'\n\
             sleep 10 &\n\
             wait $!\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        // SAFETY: serialized by CODEX_BIN_LOCK.
        unsafe { std::env::set_var("SWITCHBOARD_CODEX_BIN", &script) };

        let runs = Runs::default();
        let info = runs
            .start(Start {
                agent: Agent::Codex,
                session_id: None,
                cwd: dir.to_string_lossy().into_owned(),
                prompt: "ping".into(),
                mode: Mode::Read,
                base: 0,
            })
            .unwrap();
        let run = runs.get(info.id).unwrap();
        let mut rx = run.subscribe();
        while run.info().session_id.is_none() {
            rx.changed().await.unwrap();
        }
        run.stop_with_grace(Duration::from_secs(60), Duration::from_secs(60));
        run.stop();
        tokio::time::timeout(Duration::from_secs(3), async {
            while !run.finished() {
                rx.changed().await.unwrap();
            }
        })
        .await
        .expect("second stop should escalate immediately to SIGTERM");
        assert_eq!(run.info().state, RunState::Stopped);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
