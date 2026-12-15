//! Follow-ups. Only the worker dispatches queued prompts; HTTP requests can
//! change the pending list even while a transcript is being read. Pending
//! items are saved to a file. After a restart they load paused and are never
//! sent until the user resumes the queue.

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};

use crate::model::{Agent, RunState};
use crate::runs::{Mode, Run, RunInfo, Runs, Start};
use crate::{ApiError, App, AppState, StartRun, bad, not_found, prepare_run};

const MAX_ITEMS: usize = 50;
const MAX_TOTAL: usize = 256;
const MAX_PROMPT: usize = 64 * 1024;
const MAX_RECENT: usize = 512;

#[derive(Deserialize)]
pub struct Enqueue {
    run_id: u64,
    prompt: String,
    mode: Mode,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    effort: Option<String>,
    request_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Update {
    paused: Option<bool>,
    remove: Option<u64>,
    r#move: Option<Move>,
    edit: Option<Edit>,
    clear: Option<bool>,
}

#[derive(Deserialize)]
struct Move {
    id: u64,
    before: Option<u64>,
}

#[derive(Deserialize)]
struct Edit {
    id: u64,
    prompt: String,
    mode: Mode,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    effort: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Item {
    id: u64,
    prompt: String,
    mode: Mode,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    effort: Option<String>,
    created: u64,
    #[serde(skip)]
    request_id: String,
}

#[derive(Clone, Serialize)]
pub struct QueueInfo {
    id: u64,
    agent: Agent,
    session_id: Option<String>,
    run_id: u64,
    origin_run_id: u64,
    items: Vec<Item>,
    paused: bool,
    error: Option<String>,
    /// True after a restart until the user resumes the queue.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    restored: bool,
}

/// The saved form of a queue. An item that was sent but not finished is
/// saved at the head, because a restart interrupts its run.
#[derive(Deserialize, Serialize)]
struct Saved {
    id: u64,
    agent: Agent,
    session_id: Option<String>,
    run_id: u64,
    origin_run_id: u64,
    cwd: String,
    items: Vec<Item>,
}

const RESTORED: &str =
    "Restored after a server restart. Nothing was sent. Resume the queue to send these messages.";

struct Queue {
    info: QueueInfo,
    cwd: String,
    // Pin only until completion: Runs can evict a finished run before a tick.
    watching: Option<Arc<Run>>,
    // Not editable once spawned. Restore it at the head on failure or stop.
    sent: Option<Item>,
}

impl Queue {
    fn new(id: u64, origin_run_id: u64, run: Arc<Run>) -> Self {
        let info = run.info();
        Self {
            info: QueueInfo {
                id,
                agent: info.agent,
                session_id: info.session_id,
                run_id: info.id,
                origin_run_id,
                items: Vec::new(),
                paused: false,
                error: None,
                restored: false,
            },
            cwd: info.cwd,
            watching: Some(run),
            sent: None,
        }
    }

    fn follows(&self, agent: Agent, session: &str) -> bool {
        self.info.agent == agent && self.info.session_id.as_deref() == Some(session)
    }

    fn pause(&mut self, reason: impl Into<String>) {
        self.info.paused = true;
        self.info.error = Some(reason.into());
    }

    fn started(&mut self, runs: &Runs, info: &RunInfo) {
        self.info.run_id = info.id;
        self.info.session_id = info.session_id.clone();
        self.cwd = info.cwd.clone();
        self.watching = runs.get(info.id);
    }

    fn refresh(&mut self) {
        let Some(run) = &self.watching else { return };
        let (session, state) = run.progress();
        self.info.session_id = session;
        if state == RunState::Running {
            return;
        }
        let stopped = run.stop_requested() || state == RunState::Stopped;
        self.watching = None;
        if stopped || state == RunState::Error {
            if let Some(item) = self.sent.take() {
                self.info.items.insert(0, item);
                self.pause(if stopped {
                    "The queued run was stopped. Edit or remove the first message, or resume to retry."
                } else {
                    "The queued run failed. Edit or remove the first message, or resume to retry."
                });
            } else {
                self.pause(if stopped {
                    "The run was stopped."
                } else {
                    "The run failed."
                });
            }
        } else {
            self.sent = None;
            if self.info.session_id.as_deref().is_none_or(str::is_empty) {
                self.pause("The agent did not report a session ID.");
            }
        }
    }

    fn len(&self) -> usize {
        self.info.items.len() + usize::from(self.sent.is_some())
    }

    fn ready(&self) -> bool {
        self.watching.is_none() && !self.info.paused && !self.info.items.is_empty()
    }

    fn saved(&self) -> Saved {
        Saved {
            id: self.info.id,
            agent: self.info.agent,
            session_id: self.info.session_id.clone(),
            run_id: self.info.run_id,
            origin_run_id: self.info.origin_run_id,
            cwd: self.cwd.clone(),
            items: self.sent.iter().chain(&self.info.items).cloned().collect(),
        }
    }

    fn restore(saved: Saved) -> Self {
        Self {
            info: QueueInfo {
                id: saved.id,
                agent: saved.agent,
                session_id: saved.session_id,
                run_id: saved.run_id,
                origin_run_id: saved.origin_run_id,
                items: saved.items,
                paused: true,
                error: Some(RESTORED.to_string()),
                restored: true,
            },
            cwd: saved.cwd,
            watching: None,
            sent: None,
        }
    }
}

fn validate_prompt(prompt: &str) -> Result<(), ApiError> {
    if prompt.trim().is_empty() {
        return Err(bad("The prompt is empty."));
    }
    if prompt.len() > MAX_PROMPT || prompt.contains('\0') {
        return Err(bad("Prompts must be at most 64 KiB and contain no NULs."));
    }
    Ok(())
}

fn validate_model(model: Option<&str>) -> Result<(), ApiError> {
    model.map_or(Ok(()), |m| crate::runs::validate_model(m).map_err(bad))
}

fn validate_effort(agent: Agent, effort: Option<&str>) -> Result<(), ApiError> {
    effort.map_or(Ok(()), |e| {
        crate::runs::validate_effort(agent, e).map_err(bad)
    })
}

fn position(items: &[Item], id: u64) -> Result<usize, ApiError> {
    items.iter().position(|i| i.id == id).ok_or_else(not_found)
}

impl QueueInfo {
    fn apply(&mut self, patch: Update) -> Result<(), ApiError> {
        if patch.clear == Some(true) {
            self.items.clear();
        }
        if let Some(id) = patch.remove {
            self.items.remove(position(&self.items, id)?);
        }
        if let Some(edit) = patch.edit {
            validate_prompt(&edit.prompt)?;
            validate_model(edit.model.as_deref())?;
            validate_effort(self.agent, edit.effort.as_deref())?;
            let index = position(&self.items, edit.id)?;
            self.items[index].prompt = edit.prompt;
            self.items[index].mode = edit.mode;
            self.items[index].model = edit.model;
            self.items[index].effort = edit.effort;
        }
        if let Some(m) = patch.r#move {
            let from = position(&self.items, m.id)?;
            if m.before != Some(m.id) {
                let item = self.items.remove(from);
                let to = match m.before {
                    Some(id) => position(&self.items, id)?,
                    None => self.items.len(),
                };
                self.items.insert(to, item);
            }
        }
        if let Some(paused) = patch.paused {
            self.paused = paused;
            self.restored &= paused;
        }
        if !self.paused || self.items.is_empty() {
            self.error = None;
        }
        Ok(())
    }
}

struct Book {
    next: u64,
    queues: Vec<Queue>,
    // Pending requests never expire. Retain removed/dispatched IDs separately.
    recent: VecDeque<(String, u64)>,
    preparing: HashSet<(Agent, String)>,
    path: Option<PathBuf>,
    /// The last JSON that was written, to skip writes when nothing changed.
    written: String,
}

impl Default for Book {
    fn default() -> Self {
        // Open tabs retain queue IDs across restarts. Unix microseconds fit
        // exactly in JavaScript numbers and leave room for the counter.
        let next = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock precedes the Unix epoch")
            .as_micros() as u64;
        Self {
            next,
            queues: Vec::new(),
            recent: VecDeque::new(),
            preparing: HashSet::new(),
            path: None,
            written: String::new(),
        }
    }
}

impl Book {
    fn save(&mut self) {
        let Some(path) = &self.path else { return };
        let saved: Vec<Saved> = self
            .queues
            .iter()
            .filter(|q| q.len() > 0)
            .map(Queue::saved)
            .collect();
        let Ok(json) = serde_json::to_string(&saved) else {
            return;
        };
        if json == self.written {
            return;
        }
        match crate::config::write_atomic(path, &saved) {
            Ok(()) => self.written = json,
            Err(e) => eprintln!("queues: cannot save {}: {e:#}", path.display()),
        }
    }

    fn remember(&mut self, item: &Item, id: u64) {
        self.recent.push_back((item.request_id.clone(), id));
        if self.recent.len() > MAX_RECENT {
            self.recent.pop_front();
        }
    }

    fn refresh(&mut self) {
        for queue in &mut self.queues {
            queue.refresh();
        }
    }

    fn for_run(&mut self, id: u64, latest: Option<&RunInfo>) -> Option<&mut Queue> {
        self.queues.iter_mut().find(|q| {
            q.info.origin_run_id == id
                || q.info.run_id == id
                || latest.is_some_and(|r| {
                    r.id == q.info.run_id
                        || r.session_id.as_ref().is_some_and(|s| q.follows(r.agent, s))
                })
        })
    }

    fn enqueue(&mut self, runs: &Runs, body: Enqueue) -> Result<QueueInfo, ApiError> {
        if body.request_id.trim().is_empty() || body.request_id.len() > 128 {
            return Err(bad("A request ID of at most 128 bytes is required."));
        }
        self.refresh();
        let recent = self.recent.iter().find(|(key, _)| *key == body.request_id);
        if let Some(q) = self.queues.iter().find(|q| {
            recent.is_some_and(|(_, id)| *id == q.info.id)
                || q.info
                    .items
                    .iter()
                    .chain(&q.sent)
                    .any(|i| i.request_id == body.request_id)
        }) {
            return Ok(q.info.clone());
        }
        validate_prompt(&body.prompt)?;
        validate_model(body.model.as_deref())?;
        if self.queues.iter().map(Queue::len).sum::<usize>() >= MAX_TOTAL {
            return Err(conflict("The server's message queues are full."));
        }
        let latest = runs.latest(body.run_id);
        let target = latest.as_ref().map(|r| r.info());
        let agent = self
            .for_run(body.run_id, target.as_ref())
            .map(|q| q.info.agent)
            .or_else(|| target.as_ref().map(|r| r.agent))
            .ok_or_else(not_found)?;
        validate_effort(agent, body.effort.as_deref())?;
        self.next += 1;
        let item_id = self.next;
        let queue = match self.for_run(body.run_id, target.as_ref()) {
            Some(queue) => queue,
            None => {
                let mut queue = Queue::new(item_id, body.run_id, latest.ok_or_else(not_found)?);
                queue.refresh();
                self.queues.push(queue);
                self.queues.last_mut().unwrap()
            }
        };
        if queue.len() >= MAX_ITEMS {
            return Err(conflict("This queue is full."));
        }
        queue.info.items.push(Item {
            id: item_id,
            prompt: body.prompt,
            mode: body.mode,
            model: body.model,
            effort: body.effort,
            created: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            request_id: body.request_id,
        });
        let info = queue.info.clone();
        self.save();
        Ok(info)
    }

    fn update(&mut self, id: u64, patch: Update) -> Result<QueueInfo, ApiError> {
        let q = self
            .queues
            .iter_mut()
            .find(|q| q.info.id == id)
            .ok_or_else(not_found)?;
        q.refresh();
        // Validate the whole patch before changing any pending item.
        let mut next = q.info.clone();
        next.apply(patch)?;
        let previous = std::mem::replace(&mut q.info, next.clone());
        for item in previous.items {
            if !next.items.iter().any(|i| i.id == item.id) {
                self.remember(&item, id);
            }
        }
        self.save();
        Ok(next)
    }
}

fn conflict(msg: impl Into<String>) -> ApiError {
    (StatusCode::CONFLICT, msg.into())
}

#[derive(Default)]
pub struct Queues(Mutex<Book>);

impl Queues {
    /// Load saved queues from `path`. They are paused: a restart never sends a prompt.
    pub fn open(path: PathBuf) -> anyhow::Result<Self> {
        use anyhow::Context;
        let saved: Vec<Saved> = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text)
                .with_context(|| format!("parse queues {}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e).with_context(|| format!("read queues {}", path.display())),
        };
        let mut book = Book {
            queues: saved
                .into_iter()
                .filter(|s| !s.items.is_empty())
                .map(Queue::restore)
                .collect(),
            ..Book::default()
        };
        // New IDs must not collide with restored queue and item IDs.
        let last = book
            .queues
            .iter()
            .flat_map(|q| std::iter::once(q.info.id).chain(q.info.items.iter().map(|i| i.id)));
        book.next = last.fold(book.next, u64::max);
        book.path = Some(path);
        book.save();
        Ok(Self(Mutex::new(book)))
    }
}

// A cancelled HTTP request must also release its session reservation.
struct Reservation<'a> {
    queues: &'a Queues,
    key: (Agent, String),
}

struct Dispatch<'a> {
    _reservation: Reservation<'a>,
    previous: u64,
    item_id: u64,
    body: StartRun,
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        self.queues.0.lock().unwrap().preparing.remove(&self.key);
    }
}

impl Queues {
    fn reserve(
        &self,
        book: &mut Book,
        agent: Agent,
        session: &str,
    ) -> Result<Reservation<'_>, ApiError> {
        let key = (agent, session.to_owned());
        if !book.preparing.insert(key.clone()) {
            return Err(conflict("This session is already starting a run."));
        }
        Ok(Reservation { queues: self, key })
    }

    pub async fn start_manual(&self, app: &Arc<App>, body: StartRun) -> Result<RunInfo, ApiError> {
        let _reservation = if let Some(session) = &body.session_id {
            let mut book = self.0.lock().unwrap();
            book.refresh();
            if app.runs.busy(body.agent, session)
                || book.queues.iter().any(|q| {
                    q.follows(body.agent, session)
                        && (q.watching.is_some() || (!q.info.paused && !q.info.items.is_empty()))
                })
            {
                return Err(conflict(
                    "This session has a run or queued messages in progress.",
                ));
            }
            Some(self.reserve(&mut book, body.agent, session)?)
        } else {
            None
        };
        let start = prepare_run(app.clone(), body, None).await?;
        let mut book = self.0.lock().unwrap();
        book.refresh();
        let info = app.runs.start(start).map_err(conflict)?;
        if let Some(session) = &info.session_id {
            for q in &mut book.queues {
                if q.follows(info.agent, session) {
                    q.started(&app.runs, &info);
                }
            }
        }
        Ok(info)
    }

    pub fn stop(&self, runs: &Runs, id: u64) -> Result<(), ApiError> {
        let mut book = self.0.lock().unwrap();
        book.refresh();
        let latest = runs.latest(id).map(|run| run.info());
        if let Some(q) = book.for_run(id, latest.as_ref()) {
            if !q.info.paused {
                q.pause("Queue paused by Stop.");
            }
            // Dispatch may have won the lock before a stale UI sent Stop.
            // Only follow the stop into a worker-owned run, never a manual one.
            if q.info.run_id != id
                && q.sent.is_some()
                && let Some(active) = &q.watching
            {
                active.stop();
            }
        } else if latest.is_none() {
            return Err(not_found());
        }
        book.save();
        if let Some(run) = runs.get(id) {
            run.stop();
        }
        Ok(())
    }

    fn pending(&self) -> Vec<u64> {
        let mut book = self.0.lock().unwrap();
        book.refresh();
        let Book { queues, recent, .. } = &mut *book;
        queues.retain(|q| q.len() > 0 || recent.iter().any(|(_, id)| *id == q.info.id));
        let ready = queues
            .iter()
            .filter(|q| q.ready())
            .map(|q| q.info.id)
            .collect();
        book.save();
        ready
    }

    fn begin(&self, id: u64) -> Option<Dispatch<'_>> {
        let mut book = self.0.lock().unwrap();
        let q = book
            .queues
            .iter_mut()
            .find(|q| q.info.id == id && q.ready())?;
        let Some(session) = q.info.session_id.clone().filter(|s| !s.is_empty()) else {
            q.pause("The agent did not report a session ID.");
            return None;
        };
        let head = &q.info.items[0];
        let previous = q.info.run_id;
        let item_id = head.id;
        let body = StartRun {
            agent: q.info.agent,
            cwd: Some(q.cwd.clone()),
            session_id: Some(session.clone()),
            prompt: head.prompt.clone(),
            mode: head.mode,
            model: head.model.clone(),
            effort: head.effort.clone(),
        };
        Some(Dispatch {
            _reservation: self.reserve(&mut book, body.agent, &session).ok()?,
            previous,
            item_id,
            body,
        })
    }

    fn commit(&self, runs: &Runs, id: u64, item_id: u64, prepared: Result<Start, ApiError>) {
        let mut book = self.0.lock().unwrap();
        let Some(q) = book
            .queues
            .iter_mut()
            .find(|q| q.info.id == id && q.ready())
        else {
            return;
        };
        let head = &q.info.items[0];
        if head.id != item_id {
            return;
        }
        // No await between this check, spawning and advancing the head. A
        // concurrent edit wins even when it kept the same item ID.
        let result = prepared.and_then(|mut start| {
            start.prompt.clone_from(&head.prompt);
            start.mode = head.mode;
            start.model.clone_from(&head.model);
            start.effort.clone_from(&head.effort);
            runs.start(start).map_err(conflict)
        });
        match result {
            Ok(info) => {
                q.started(runs, &info);
                let item = q.info.items.remove(0);
                q.sent = Some(item.clone());
                book.remember(&item, id);
            }
            Err((StatusCode::NOT_FOUND, _)) => q.pause("Cannot find the saved session."),
            Err((_, message)) => q.pause(message),
        }
        book.save();
    }
}

pub async fn worker(app: Arc<App>) {
    loop {
        tick(&app).await;
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

async fn tick(app: &Arc<App>) {
    for id in app.queues.pending() {
        if let Some(dispatch) = app.queues.begin(id) {
            let prepared = prepare_run(app.clone(), dispatch.body, Some(dispatch.previous)).await;
            app.queues.commit(&app.runs, id, dispatch.item_id, prepared);
        }
    }
}

pub async fn list(State(app): AppState) -> Json<Vec<QueueInfo>> {
    let mut book = app.queues.0.lock().unwrap();
    book.refresh();
    Json(book.queues.iter().map(|q| q.info.clone()).collect())
}

pub async fn enqueue(
    State(app): AppState,
    Json(body): Json<Enqueue>,
) -> Result<Json<QueueInfo>, ApiError> {
    app.queues
        .0
        .lock()
        .unwrap()
        .enqueue(&app.runs, body)
        .map(Json)
}

pub async fn update(
    State(app): AppState,
    Path(id): Path<u64>,
    Json(patch): Json<Update>,
) -> Result<Json<QueueInfo>, ApiError> {
    app.queues.0.lock().unwrap().update(id, patch).map(Json)
}

#[cfg(test)]
mod tests;
