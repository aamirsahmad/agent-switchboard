//! Start agents in headless mode and keep their events.
//!
//! One run is one agent process that handles one prompt. The process prints
//! JSON lines. A parser converts them to events. Each run keeps all of its
//! events, so a client can connect late or connect again.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;

use crate::model::{Activity, Agent, Event, Kind, ModelInfo, PendingKind, RunState, Usage};
use crate::parse::Live;
use crate::push::{Category, Notice};

const STOP_NONE: u8 = 0;
const STOP_INT: u8 = 1;
const STOP_TERM: u8 = 2;
const STOP_KILL: u8 = 3;

const SIGINT_GRACE: Duration = Duration::from_secs(2);
const SIGTERM_GRACE: Duration = Duration::from_secs(3);

/// What the agent can do without a person who approves it.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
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
    pub mode: Mode,
    pub state: RunState,
    #[serde(flatten)]
    pub model_info: Option<ModelInfo>,
    /// Usage, current tool, and pending question from the live events.
    #[serde(flatten)]
    pub activity: Activity,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Number of transcript events that the session had before this run.
    pub base: usize,
    pub started: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished: Option<u64>,
}

/// Detail of a run that was still running when the server stopped.
const INTERRUPTED: &str = "Server restarted while running.";
/// Number of run records that the history file keeps.
const MAX_RECORDS: usize = 500;
/// Characters of the prompt that a record keeps.
const MAX_RECORD_PROMPT: usize = 2000;

/// The durable part of a run. Events are not saved: transcripts keep them.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
struct Record {
    id: u64,
    agent: Agent,
    session_id: Option<String>,
    cwd: String,
    prompt: String,
    mode: Mode,
    model: Option<String>,
    effort: Option<String>,
    state: RunState,
    detail: Option<String>,
    started: u64,
    finished: Option<u64>,
    base: usize,
    usage: Option<Usage>,
}

impl Record {
    fn new(info: &RunInfo, requested: &(Option<String>, Option<String>)) -> Self {
        let (model, effort) = match &info.model_info {
            Some(m) => (
                Some(m.model.clone()),
                m.effort.clone().or(requested.1.clone()),
            ),
            None => requested.clone(),
        };
        let mut prompt: String = info.prompt.chars().take(MAX_RECORD_PROMPT).collect();
        if prompt.len() < info.prompt.len() {
            prompt.push('…');
        }
        Self {
            id: info.id,
            agent: info.agent,
            session_id: info.session_id.clone(),
            cwd: info.cwd.clone(),
            prompt,
            mode: info.mode,
            model,
            effort,
            state: info.state,
            detail: info.detail.clone(),
            started: info.started,
            finished: info.finished,
            base: info.base,
            usage: info.activity.usage.clone(),
        }
    }

    fn info(&self) -> RunInfo {
        let mut activity = Activity::default();
        activity.usage = self.usage.clone();
        RunInfo {
            id: self.id,
            agent: self.agent,
            session_id: self.session_id.clone(),
            cwd: self.cwd.clone(),
            prompt: self.prompt.clone(),
            mode: self.mode,
            state: self.state,
            model_info: self.model.clone().map(|model| ModelInfo {
                model,
                effort: self.effort.clone(),
            }),
            activity,
            detail: self.detail.clone(),
            base: self.base,
            started: self.started,
            finished: self.finished,
        }
    }
}

/// Run records in a JSON file, oldest first.
struct History {
    path: PathBuf,
    records: Mutex<Vec<Record>>,
}

impl History {
    fn save(&self, record: Record) {
        let mut records = self.records.lock().unwrap();
        match records.iter_mut().find(|r| r.id == record.id) {
            Some(r) => *r = record,
            None => records.push(record),
        }
        let excess = records.len().saturating_sub(MAX_RECORDS);
        records.drain(..excess);
        if let Err(e) = crate::config::write_atomic(&self.path, &*records) {
            eprintln!("run history: cannot save {}: {e:#}", self.path.display());
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub struct Run {
    /// The requested session remains busy even if the agent reports a fork.
    source_session_id: Option<String>,
    /// The model and effort that the run asked for.
    requested: (Option<String>, Option<String>),
    history: Option<Arc<History>>,
    info: Mutex<RunInfo>,
    events: Mutex<Vec<Event>>,
    /// Sends a notification after each new event and at the end of the run.
    changed: watch::Sender<()>,
    pid: Mutex<Option<u32>>,
    stop_stage: AtomicU8,
    /// Receives questions, approvals, and the end of the run.
    notices: Option<UnboundedSender<Notice>>,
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

    pub fn progress(&self) -> (Option<String>, RunState) {
        let info = self.info.lock().unwrap();
        (info.session_id.clone(), info.state)
    }

    /// Estimate the transcript boundary only when the agent hasn't written its
    /// file yet. Streaming replacements and deltas aren't separate messages.
    pub fn resume_fallback(&self, agent: Agent, session: &str) -> Option<(String, usize)> {
        let info = self.info();
        if info.agent != agent
            || info.session_id.as_deref() != Some(session)
            || info.state == RunState::Running
        {
            return None;
        }
        let events = self.events.lock().unwrap();
        let mut blocks = HashSet::new();
        let mut count = info.base;
        for event in events.iter() {
            match event {
                Event::Block { id, kind, .. } if *kind != Kind::Notice && blocks.insert(id) => {
                    count += 1;
                }
                Event::ToolResult { .. } => count += 1,
                _ => {}
            }
        }
        Some((info.cwd, count))
    }

    fn busy(&self, agent: Agent, session: &str) -> bool {
        let info = self.info.lock().unwrap();
        info.state == RunState::Running
            && info.agent == agent
            && (info.session_id.as_deref() == Some(session)
                || self.source_session_id.as_deref() == Some(session))
    }

    pub fn stop_requested(&self) -> bool {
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

    fn save(&self) {
        if let Some(history) = &self.history {
            history.save(Record::new(&self.info(), &self.requested));
        }
    }

    fn push(&self, event: Event) {
        if let Event::Session { session_id } = &event {
            self.info.lock().unwrap().session_id = Some(session_id.clone());
            self.save();
        }
        let asked = {
            let mut info = self.info.lock().unwrap();
            let before = info.activity.pending.as_ref().map(|p| p.tool.id.clone());
            info.activity.apply(&event);
            info.activity
                .pending
                .clone()
                .filter(|p| Some(&p.tool.id) != before.as_ref())
        };
        if let Some(p) = asked {
            let category = match p.kind {
                PendingKind::Question => Category::Question,
                PendingKind::Approval => Category::Approval,
            };
            self.notify(category, &p.tool.summary);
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
        {
            let mut info = self.info.lock().unwrap();
            info.state = state;
            info.finished = Some(now());
        }
        self.save();
        self.changed.send_replace(());
        match state {
            RunState::Done => self.notify(Category::Review, ""),
            // The first line is the exit status, not the agent's output.
            RunState::Error => self.notify(
                Category::Failed,
                self.info().detail.as_deref().unwrap_or(""),
            ),
            _ => {}
        }
    }

    fn notify(&self, category: Category, summary: &str) {
        let Some(tx) = &self.notices else { return };
        let info = self.info();
        let _ = tx.send(Notice {
            category,
            run_id: info.id,
            agent: info.agent,
            session_id: info.session_id,
            prompt: crate::push::truncate(&info.prompt, 60),
            summary: crate::push::truncate(summary, 100),
        });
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
    pub model: Option<String>,
    pub effort: Option<String>,
    pub base: usize,
}

/// Number of finished runs that the server keeps.
const MAX_FINISHED: usize = 50;

#[derive(Default)]
pub struct Runs {
    map: Mutex<HashMap<u64, Arc<Run>>>,
    next: AtomicU64,
    history: Option<Arc<History>>,
    notices: Option<UnboundedSender<Notice>>,
}

impl Runs {
    /// Load the run history from `path`. A run that was still running is
    /// marked as failed. Nothing is started again.
    pub fn open(path: PathBuf) -> anyhow::Result<Self> {
        let mut records: Vec<Record> = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text)
                .with_context(|| format!("parse run history {}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                return Err(e).with_context(|| format!("read run history {}", path.display()));
            }
        };
        records.sort_by_key(|r| r.id);
        let mut changed = false;
        for record in &mut records {
            if record.state == RunState::Running {
                record.state = RunState::Error;
                record.detail = Some(INTERRUPTED.to_string());
                changed = true;
            }
        }
        if changed {
            crate::config::write_atomic(&path, &records)?;
        }
        let next = records.last().map_or(0, |r| r.id);
        let mut map = HashMap::new();
        for record in records.iter().rev().take(MAX_FINISHED) {
            map.insert(
                record.id,
                Arc::new(Run {
                    source_session_id: record.session_id.clone(),
                    requested: (record.model.clone(), record.effort.clone()),
                    history: None,
                    info: Mutex::new(record.info()),
                    events: Mutex::new(Vec::new()),
                    changed: watch::Sender::new(()),
                    pid: Mutex::new(None),
                    stop_stage: AtomicU8::new(STOP_NONE),
                    // A restored run never notifies.
                    notices: None,
                }),
            );
        }
        Ok(Self {
            map: Mutex::new(map),
            next: AtomicU64::new(next),
            history: Some(Arc::new(History {
                path,
                records: Mutex::new(records),
            })),
            notices: None,
        })
    }

    /// Send notices of the runs that start after this call.
    pub fn with_notices(mut self, tx: UnboundedSender<Notice>) -> Self {
        self.notices = Some(tx);
        self
    }

    pub fn get(&self, id: u64) -> Option<Arc<Run>> {
        self.map.lock().unwrap().get(&id).cloned()
    }

    pub fn busy(&self, agent: Agent, session: &str) -> bool {
        self.map
            .lock()
            .unwrap()
            .values()
            .any(|r| r.busy(agent, session))
    }

    /// Follow continuations in start order, including a resume that forked.
    /// An enqueue can arrive after another tab has already started the next run.
    pub fn latest(&self, id: u64) -> Option<Arc<Run>> {
        let map = self.map.lock().unwrap();
        let mut latest = map.get(&id)?;
        let mut newer: Vec<_> = map.iter().filter(|(key, _)| **key > id).collect();
        newer.sort_unstable_by_key(|(key, _)| **key);
        for (_, run) in newer {
            let current = latest.info.lock().unwrap();
            let Some(session) = &current.session_id else {
                break;
            };
            let next = run.info.lock().unwrap();
            if next.agent == current.agent
                && (run.source_session_id.as_ref() == Some(session)
                    || next.session_id.as_ref() == Some(session))
            {
                latest = run;
            }
        }
        Some(latest.clone())
    }

    /// All runs, newest first. Saved records add runs that are no longer in memory.
    pub fn list(&self) -> Vec<RunInfo> {
        let map = self.map.lock().unwrap();
        let mut list: Vec<RunInfo> = map.values().map(|r| r.info()).collect();
        if let Some(history) = &self.history {
            let records = history.records.lock().unwrap();
            list.extend(
                records
                    .iter()
                    .filter(|r| !map.contains_key(&r.id))
                    .map(Record::info),
            );
        }
        drop(map);
        list.sort_by_key(|r| std::cmp::Reverse(r.id));
        list
    }

    pub fn start(&self, start: Start) -> Result<RunInfo, String> {
        // Hold the lock until the run is in the map, so that two requests
        // cannot start the same session at the same time.
        let mut map = self.map.lock().unwrap();
        if let Some(session) = &start.session_id
            && map.values().any(|r| r.busy(start.agent, session))
        {
            return Err("This session has a run in progress.".to_string());
        }

        let (program, args, prompt_on_stdin) = command(
            start.agent,
            start.session_id.as_deref(),
            start.mode,
            start.model.as_deref(),
            start.effort.as_deref(),
            &start.prompt,
        );
        let child = spawn_child(&program, &args, &start.cwd, prompt_on_stdin)?;

        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        let run = Arc::new(Run {
            source_session_id: start.session_id.clone(),
            requested: (start.model.clone(), start.effort.clone()),
            history: self.history.clone(),
            info: Mutex::new(RunInfo {
                id,
                agent: start.agent,
                session_id: start.session_id.clone(),
                cwd: start.cwd.clone(),
                prompt: start.prompt.clone(),
                mode: start.mode,
                state: RunState::Running,
                model_info: None,
                activity: Activity::default(),
                detail: None,
                base: start.base,
                started: now(),
                finished: None,
            }),
            events: Mutex::new(Vec::new()),
            changed: watch::Sender::new(()),
            pid: Mutex::new(child.id()),
            stop_stage: AtomicU8::new(STOP_NONE),
            notices: self.notices.clone(),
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
        run.save();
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
        let model = start.model;
        let effort = start.effort;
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
                    let (program, args, prompt_on_stdin) = command_with(
                        agent,
                        session_id.as_deref(),
                        mode,
                        model.as_deref(),
                        effort.as_deref(),
                        &prompt,
                        true,
                    );
                    match spawn_child(&program, &args, &cwd, prompt_on_stdin) {
                        Ok(next) => {
                            run.info.lock().unwrap().session_id = None;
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

/// A model ID becomes one argument. Allow only plain IDs such as
/// `claude-opus-4`, `openai/gpt-5.5` or `opus[1m]`.
pub fn validate_model(model: &str) -> Result<(), String> {
    let valid = |c: char| c.is_ascii_alphanumeric() || "._-:/@[]".contains(c);
    if model.is_empty() || model.len() > 128 || model.starts_with('-') || !model.chars().all(valid)
    {
        return Err(format!("The model `{model}` is not a valid model ID."));
    }
    Ok(())
}

/// Reasoning effort values accepted by each local CLI.
pub fn allowed_efforts(agent: Agent) -> &'static [&'static str] {
    match agent {
        Agent::Claude => &["low", "medium", "high", "xhigh", "max"],
        Agent::Codex => &["none", "minimal", "low", "medium", "high", "xhigh", "max"],
        Agent::Agy => &["none", "low", "medium", "high", "xhigh", "max"],
    }
}

pub fn is_known_effort(effort: &str) -> bool {
    matches!(
        effort,
        "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
    )
}

pub fn validate_effort(agent: Agent, effort: &str) -> Result<(), String> {
    if allowed_efforts(agent).contains(&effort) {
        return Ok(());
    }
    let name = match agent {
        Agent::Claude => "Claude",
        Agent::Codex => "Codex",
        Agent::Agy => "agy",
    };
    Err(format!(
        "The reasoning effort `{effort}` is not supported for {name}."
    ))
}

fn command(
    agent: Agent,
    session: Option<&str>,
    mode: Mode,
    model: Option<&str>,
    effort: Option<&str>,
    prompt: &str,
) -> (String, Vec<String>, bool) {
    command_with(agent, session, mode, model, effort, prompt, false)
}

fn command_with(
    agent: Agent,
    session: Option<&str>,
    mode: Mode,
    model: Option<&str>,
    effort: Option<&str>,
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
    let effort_config;
    match agent {
        Agent::Claude => {
            args.extend(["-p", "--output-format", "stream-json", "--verbose"]);
            args.extend(["--include-partial-messages", "--permission-mode"]);
            args.push(match mode {
                Mode::Read => "plan",
                Mode::Edit => "acceptEdits",
                Mode::Full => "bypassPermissions",
            });
            if let Some(model) = model {
                args.extend(["--model", model]);
            }
            if let Some(effort) = effort {
                args.extend(["--effort", effort]);
            }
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
            if let Some(model) = model {
                args.extend(["--model", model]);
            }
            if let Some(effort) = effort {
                effort_config = format!("model_reasoning_effort=\"{effort}\"");
                args.extend(["-c", effort_config.as_str()]);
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
            if let Some(model) = model {
                args.extend(["--model", model]);
            }
            if let Some(effort) = effort {
                args.extend(["--effort", effort]);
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
pub(crate) static CODEX_BIN_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_resume_commands() {
        let (_, args, stdin) = command(Agent::Codex, Some("abc"), Mode::Read, None, None, "hi");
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
        let (_, args, stdin) = command(Agent::Agy, Some("abc"), Mode::Full, None, None, "-x");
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
        let (_, args, _) = command(Agent::Claude, None, Mode::Edit, None, None, "hi");
        assert!(args.ends_with(&["--permission-mode".to_string(), "acceptEdits".to_string()]));
    }

    #[test]
    fn builds_codex_fork_command() {
        let (_, args, stdin) = command_with(
            Agent::Codex,
            Some("abc"),
            Mode::Edit,
            None,
            None,
            "hi",
            true,
        );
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

    #[test]
    fn passes_model_to_each_agent() {
        let model = Some("openai/gpt-5.5");
        let (_, args, _) = command(Agent::Claude, Some("abc"), Mode::Edit, model, None, "hi");
        assert!(args.ends_with(&[
            "--model".into(),
            "openai/gpt-5.5".into(),
            "--resume".into(),
            "abc".into()
        ]));
        for fork in [false, true] {
            let (_, args, _) = command_with(
                Agent::Codex,
                Some("abc"),
                Mode::Full,
                model,
                None,
                "hi",
                fork,
            );
            assert_eq!(
                args,
                [
                    "exec",
                    if fork { "fork" } else { "resume" },
                    "--json",
                    "--skip-git-repo-check",
                    "--dangerously-bypass-approvals-and-sandbox",
                    "--model",
                    "openai/gpt-5.5",
                    "abc",
                    "-"
                ]
            );
        }
        let (_, args, _) = command(Agent::Codex, None, Mode::Read, model, None, "hi");
        assert!(args.ends_with(&["--model".into(), "openai/gpt-5.5".into(), "-".into()]));
        let (_, args, _) = command(Agent::Agy, None, Mode::Read, model, None, "hi");
        assert!(args.ends_with(&["--model".into(), "openai/gpt-5.5".into()]));
    }

    #[test]
    fn passes_effort_to_each_agent() {
        let (_, args, _) = command(
            Agent::Claude,
            Some("abc"),
            Mode::Edit,
            Some("opus"),
            Some("high"),
            "hi",
        );
        assert!(args.ends_with(&[
            "--model".into(),
            "opus".into(),
            "--effort".into(),
            "high".into(),
            "--resume".into(),
            "abc".into()
        ]));
        for fork in [false, true] {
            let (_, args, _) = command_with(
                Agent::Codex,
                Some("abc"),
                Mode::Full,
                None,
                Some("xhigh"),
                "hi",
                fork,
            );
            assert_eq!(
                args,
                [
                    "exec",
                    if fork { "fork" } else { "resume" },
                    "--json",
                    "--skip-git-repo-check",
                    "--dangerously-bypass-approvals-and-sandbox",
                    "-c",
                    "model_reasoning_effort=\"xhigh\"",
                    "abc",
                    "-"
                ]
            );
        }
        let (_, args, _) = command(Agent::Codex, None, Mode::Read, None, Some("minimal"), "hi");
        assert!(args.ends_with(&[
            "-c".into(),
            "model_reasoning_effort=\"minimal\"".into(),
            "-".into()
        ]));
        let (_, args, _) = command(Agent::Agy, Some("abc"), Mode::Read, None, Some("low"), "hi");
        assert!(args.ends_with(&[
            "--effort".into(),
            "low".into(),
            "--conversation".into(),
            "abc".into()
        ]));
    }

    #[test]
    fn validates_effort_per_agent() {
        for ok in ["low", "medium", "high", "xhigh", "max"] {
            assert!(validate_effort(Agent::Claude, ok).is_ok(), "claude:{ok}");
            assert!(validate_effort(Agent::Codex, ok).is_ok(), "codex:{ok}");
            assert!(validate_effort(Agent::Agy, ok).is_ok(), "agy:{ok}");
        }
        assert!(validate_effort(Agent::Codex, "none").is_ok());
        assert!(validate_effort(Agent::Codex, "minimal").is_ok());
        assert!(validate_effort(Agent::Agy, "none").is_ok());
        assert!(validate_effort(Agent::Agy, "minimal").is_err());
        assert!(validate_effort(Agent::Claude, "none").is_err());
        assert!(validate_effort(Agent::Claude, "minimal").is_err());
        for bad in ["", "HIGH", "ultra", "-c", "low;rm", "high\""] {
            for agent in [Agent::Claude, Agent::Codex, Agent::Agy] {
                assert!(validate_effort(agent, bad).is_err(), "{agent:?}:{bad}");
            }
        }
    }

    #[test]
    fn validates_model_ids() {
        for ok in [
            "opus",
            "claude-opus-4-5",
            "openai/gpt-5.5",
            "opus[1m]",
            "a:b@c_d",
        ] {
            assert!(validate_model(ok).is_ok(), "{ok}");
        }
        let long = "a".repeat(129);
        for bad in [
            "", "-m", "gpt 5", "a;rm", "$(x)", "a`b", "a\nb", "a|b", "a'b", &long,
        ] {
            assert!(validate_model(bad).is_err(), "{bad:?}");
        }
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
                model: None,
                effort: None,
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
        // An active stream must signal the end of replay without waiting for the run to finish.
        use axum::response::IntoResponse;
        use futures::StreamExt;
        run.info.lock().unwrap().state = RunState::Running;
        for start in [0, events.len()] {
            let stream = crate::run_stream(run.clone(), start).take(events.len() - start + 1);
            let response = axum::response::Sse::new(stream).into_response();
            let body = tokio::time::timeout(
                Duration::from_secs(2),
                axum::body::to_bytes(response.into_body(), 65_536),
            )
            .await
            .expect("replay checkpoint must not wait for more events")
            .unwrap();
            let text = String::from_utf8(body.to_vec()).unwrap();
            assert_eq!(text.matches("caught_up").count(), 1);
            assert!(text.trim_end().ends_with("data: ready"));
            assert_eq!(text.matches("id: ").count(), events.len() - start);
        }
        run.info.lock().unwrap().state = RunState::Done;
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn codex_forks_when_session_has_active_writer() {
        let _guard = CODEX_BIN_LOCK.lock().await;
        let dir = std::env::temp_dir().join(format!("switchboard-fork-{}", std::process::id()));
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
               case \" $* \" in *'model_reasoning_effort=\"high\"'*) ;; *) exit 3 ;; esac\n\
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
                model: None,
                effort: Some("high".into()),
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
        let dir = std::env::temp_dir().join(format!("switchboard-sigint-{}", std::process::id()));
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
                model: None,
                effort: None,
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
        let dir = std::env::temp_dir().join(format!("switchboard-escalate-{}", std::process::id()));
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
                model: None,
                effort: None,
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
        let dir = std::env::temp_dir().join(format!("switchboard-force-{}", std::process::id()));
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
                model: None,
                effort: None,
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

    async fn wait(runs: &Runs, id: u64) -> RunInfo {
        let run = runs.get(id).unwrap();
        let mut rx = run.subscribe();
        while !run.finished() {
            rx.changed().await.unwrap();
        }
        run.info()
    }

    #[tokio::test]
    async fn history_survives_restart_and_keeps_ids_unique() {
        let _guard = CODEX_BIN_LOCK.lock().await;
        let dir = std::env::temp_dir().join(format!("switchboard-history-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake-codex");
        std::fs::write(
            &script,
            "#!/bin/sh\ncat >/dev/null\n\
             echo '{\"type\":\"thread.started\",\"thread_id\":\"t1\"}'\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        // SAFETY: serialized by CODEX_BIN_LOCK.
        unsafe { std::env::set_var("SWITCHBOARD_CODEX_BIN", &script) };
        let path = dir.join("state/runs.json");
        let start = |prompt: String| Start {
            agent: Agent::Codex,
            session_id: None,
            cwd: dir.to_string_lossy().into_owned(),
            prompt,
            mode: Mode::Full,
            model: Some("m1".into()),
            effort: Some("high".into()),
            base: 3,
        };

        let runs = Runs::open(path.clone()).unwrap();
        let first = runs.start(start("x".repeat(3000))).unwrap();
        let done = wait(&runs, first.id).await;
        drop(runs);

        let runs = Runs::open(path.clone()).unwrap();
        let list = runs.list();
        assert_eq!(list.len(), 1);
        let loaded = &list[0];
        assert_eq!((loaded.id, loaded.started), (done.id, done.started));
        assert_eq!(loaded.state, RunState::Done);
        assert_eq!(loaded.mode, Mode::Full);
        assert_eq!(loaded.session_id.as_deref(), Some("t1"));
        assert_eq!(loaded.base, 3);
        assert!(loaded.finished.is_some());
        assert_eq!(
            loaded.model_info,
            Some(ModelInfo {
                model: "m1".into(),
                effort: Some("high".into())
            })
        );
        assert_eq!(loaded.prompt.chars().count(), MAX_RECORD_PROMPT + 1);
        assert!(loaded.prompt.ends_with('…'));
        // A loaded run is finished and has no events to replay.
        let run = runs.get(first.id).unwrap();
        assert!(run.finished());
        assert!(run.event(0).is_none());
        assert!(!runs.busy(Agent::Codex, "t1"));

        let second = runs.start(start("again".into())).unwrap();
        assert_eq!(second.id, first.id + 1);
        wait(&runs, second.id).await;
        let ids: Vec<u64> = Runs::open(path)
            .unwrap()
            .list()
            .iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(ids, [second.id, first.id]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Only runs that start after `with_notices` send notices.
    #[tokio::test]
    async fn runs_notify_questions_and_ends_but_restored_runs_do_not() {
        let dir = std::env::temp_dir().join(format!("switchboard-notices-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("runs.json");
        let running = serde_json::json!([{
            "id": 1, "agent": "claude", "session_id": "s", "cwd": "/tmp",
            "prompt": "hi", "mode": "edit", "model": null, "effort": null,
            "state": "running", "detail": null, "started": 100, "finished": null,
            "base": 0, "usage": null
        }]);
        std::fs::write(&path, running.to_string()).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let runs = Runs::open(path).unwrap().with_notices(tx);
        assert_eq!(runs.list()[0].detail.as_deref(), Some(INTERRUPTED));
        assert!(rx.try_recv().is_err());

        let script = dir.join("fake-claude");
        let question = r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","id":"toolu_1","name":"AskUserQuestion","input":{"questions":[{"question":"Which DB?"}]}}]}}"#;
        use std::os::unix::fs::PermissionsExt;
        // SAFETY: no other test sets this variable.
        unsafe { std::env::set_var("SWITCHBOARD_CLAUDE_BIN", &script) };
        let start = || Start {
            agent: Agent::Claude,
            session_id: Some("s".into()),
            cwd: dir.to_string_lossy().into_owned(),
            prompt: "Secret prompt\nsecond line".into(),
            mode: Mode::Edit,
            model: None,
            effort: None,
            base: 0,
        };
        for (body, expected) in [
            (
                format!("echo '{question}'"),
                vec![(Category::Question, "Which DB?"), (Category::Review, "")],
            ),
            (
                "exit 3".to_string(),
                vec![(Category::Failed, "exit status: 3")],
            ),
        ] {
            std::fs::write(&script, format!("#!/bin/sh\ncat >/dev/null\n{body}\n")).unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            let info = runs.start(start()).unwrap();
            wait(&runs, info.id).await;
            for (category, summary) in expected {
                let notice = rx.try_recv().unwrap();
                assert_eq!(
                    (notice.category, notice.summary.as_str()),
                    (category, summary)
                );
                assert_eq!(notice.key(), "claude:s");
                assert_eq!(notice.prompt, "Secret prompt");
            }
            assert!(rx.try_recv().is_err());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn running_records_load_as_interrupted() {
        let dir =
            std::env::temp_dir().join(format!("switchboard-interrupted-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("runs.json");
        let record = |id: u64, state: &str| {
            serde_json::json!({
                "id": id, "agent": "claude", "session_id": "s", "cwd": "/tmp",
                "prompt": "hi", "mode": "edit", "model": null, "effort": null,
                "state": state, "detail": null, "started": 100 + id, "finished": null,
                "base": 0, "usage": {"total": {"output": 7}}
            })
        };
        let records = serde_json::json!([record(7, "running"), record(4, "done")]);
        std::fs::write(&path, records.to_string()).unwrap();

        let runs = Runs::open(path.clone()).unwrap();
        let list = runs.list();
        assert_eq!(list.iter().map(|r| r.id).collect::<Vec<_>>(), [7, 4]);
        assert_eq!(list[0].state, RunState::Error);
        assert_eq!(list[0].detail.as_deref(), Some(INTERRUPTED));
        assert_eq!(list[0].started, 107);
        let usage = list[0].activity.usage.as_ref().unwrap();
        assert_eq!(usage.total.as_ref().unwrap().output, Some(7));
        assert_eq!(list[1].state, RunState::Done);
        assert!(!runs.busy(Agent::Claude, "s"));
        assert_eq!(runs.next.load(Ordering::SeqCst), 7);
        // The reconciled state is saved, so the next start does not depend on it.
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(!saved.contains("\"running\""));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
