//! agent-switchboard: find and control coding-agent sessions from a browser.

mod changes;
mod config;
mod dirs;
mod model;
mod parse;
mod projects;
mod push;
mod queue;
mod runs;
mod search;
mod sessions;
mod terminal;
mod worktrees;

use std::collections::HashMap;
use std::convert::Infallible;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use anyhow::Context;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use clap::Parser;
use futures::stream::{self, Stream};
use serde::Deserialize;
use serde_json::{Value, json};
use tower_http::services::{ServeDir, ServeFile};

use config::{ConfigPatch, ConfigStore};
use model::Agent;
use queue::Queues;
use runs::{Mode, Runs, Start};
use search::Search;
use sessions::{Homes, Store};

#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// Address to listen on. Use a private address, for example a Tailscale IP.
    #[arg(long, default_value = "127.0.0.1")]
    bind: IpAddr,
    #[arg(long, default_value_t = 7433)]
    port: u16,
    /// Directory with the built frontend.
    #[arg(long, default_value = "web/build")]
    web: PathBuf,
    /// Directory of the search index.
    /// [default: ~/.cache/agent-switchboard/search-index]
    #[arg(long, env = "SWITCHBOARD_INDEX_DIR")]
    index: Option<PathBuf>,
    /// File where user preferences are saved.
    /// [default: ~/.config/agent-switchboard/config.json]
    #[arg(long, env = "SWITCHBOARD_CONFIG")]
    config: Option<PathBuf>,
    /// Access token. If not set, the server makes one and saves it.
    #[arg(long, env = "SWITCHBOARD_TOKEN", hide_env_values = true)]
    token: Option<String>,
}

struct App {
    store: Store,
    runs: Runs,
    queues: Queues,
    push: push::Push,
    search: Search,
    config: ConfigStore,
    /// True until the first update of the search index is complete.
    indexing: AtomicBool,
    /// The sessions of the last index update, by search key. A search uses
    /// this copy, so that it does not read the disk for each key press.
    indexed: RwLock<Arc<HashMap<String, sessions::Session>>>,
    token: String,
}

/// Time between two updates of the search index.
const INDEX_INTERVAL: Duration = Duration::from_secs(20);
/// Time between two checks of a session file that a client watches.
const WATCH_INTERVAL: Duration = Duration::from_millis(500);

type AppState = State<Arc<App>>;
type ApiError = (StatusCode, String);

fn bad(msg: impl Into<String>) -> ApiError {
    (StatusCode::BAD_REQUEST, msg.into())
}

fn not_found() -> ApiError {
    (StatusCode::NOT_FOUND, "Not found.".to_string())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let token = match args.token {
        Some(t) => t,
        None => saved_token()?,
    };
    // An empty token lets everyone in. Other characters break the cookie.
    let valid = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    anyhow::ensure!(
        token.len() >= 8 && token.chars().all(valid),
        "the token must have 8 or more characters from A-Z, a-z, 0-9, `-` and `_`"
    );
    let index_dir = match args.index {
        Some(dir) => dir,
        None => PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?)
            .join(".cache/agent-switchboard/search-index"),
    };
    let config_path = match args.config {
        Some(path) => path,
        None => PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?)
            .join(".config/agent-switchboard/config.json"),
    };
    // Run history and pending queues live next to the config file.
    let state_dir = config_path.parent().map(PathBuf::from).unwrap_or_default();
    let (notices, notices_rx) = tokio::sync::mpsc::unbounded_channel();
    let app = Arc::new(App {
        store: Store::new(Homes::from_env()),
        runs: Runs::open(state_dir.join("runs.json"))?.with_notices(notices),
        queues: Queues::open(state_dir.join("queues.json"))?,
        push: push::Push::open(state_dir.clone())?,
        search: Search::open(&index_dir)?,
        config: ConfigStore::open(config_path)?,
        indexing: AtomicBool::new(true),
        indexed: RwLock::default(),
        token,
    });

    // The indexer. It runs in this process, on its own thread: it reads only
    // the sessions that changed, so one pass is fast after the first.
    let indexer = app.clone();
    std::thread::spawn(move || {
        loop {
            let sessions = indexer.store.list();
            match indexer.search.sync(&sessions) {
                Ok(n) => {
                    if n > 0 {
                        println!("search index: {n} sessions updated");
                    }
                    let by_key = sessions.into_iter().map(|s| (search::key(&s), s)).collect();
                    *indexer.indexed.write().unwrap() = Arc::new(by_key);
                    indexer.indexing.store(false, Ordering::Release);
                }
                Err(e) => eprintln!("search index: {e:#}"),
            }
            std::thread::sleep(INDEX_INTERVAL);
        }
    });

    tokio::spawn(queue::worker(app.clone()));
    tokio::spawn(push::worker(app.clone(), notices_rx));
    let api = Router::new()
        .route(
            "/config",
            get(get_config).post(update_config).put(update_config),
        )
        .route("/dirs", get(list_dirs))
        .route("/project", get(resolve_project))
        .route("/sessions", get(list_sessions))
        .route("/search", get(search_sessions))
        .route("/sessions/{agent}/{id}", get(get_session))
        .route("/sessions/{agent}/{id}/events", get(session_events))
        .route("/sessions/{agent}/{id}/changes", get(session_changes))
        .route("/sessions/{agent}/{id}/changes/diff", get(session_diff))
        .route(
            "/sessions/{agent}/{id}/open-terminal",
            post(terminal::open_session),
        )
        .route("/runs", get(list_runs).post(start_run))
        .route("/runs/{id}/events", get(run_events))
        .route("/runs/{id}/stop", post(stop_run))
        .route("/queues", get(queue::list).post(queue::enqueue))
        .route("/queues/{id}", post(queue::update))
        .route("/terminal/apps", get(terminal::apps))
        .route("/worktrees", get(worktrees::inspect).post(worktrees::add))
        .route("/push/key", get(push::public_key))
        .route(
            "/push/subscriptions",
            post(push::subscribe).delete(push::unsubscribe),
        )
        .layer(middleware::from_fn_with_state(app.clone(), require_token))
        .route("/login", post(login));
    let files = ServeDir::new(&args.web).fallback(ServeFile::new(args.web.join("200.html")));
    let router = Router::new()
        .nest("/api", api)
        .fallback_service(files)
        .with_state(app.clone());

    let addr = SocketAddr::new(args.bind, args.port);
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("bind {addr}"))?;
    println!("agent-switchboard: http://{addr}");
    println!("access token: {}", app.token);
    axum::serve(listener, router).await?;
    Ok(())
}

/// Read the token from the config directory. Make it on the first start.
fn saved_token() -> anyhow::Result<String> {
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
    let path = home.join(".config/agent-switchboard/token");
    if let Ok(token) = std::fs::read_to_string(&path)
        && !token.trim().is_empty()
    {
        return Ok(token.trim().to_string());
    }
    let mut bytes = [0u8; 24];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    std::fs::create_dir_all(path.parent().unwrap())?;
    // Make the file with mode 600, so that no other user can read it.
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&path)?;
    file.write_all(token.as_bytes())?;
    Ok(token)
}

/// Compare in constant time, so that timing does not show the token.
fn token_matches(given: &str, token: &str) -> bool {
    given.len() == token.len()
        && given
            .bytes()
            .zip(token.bytes())
            .fold(0, |acc, (a, b)| acc | (a ^ b))
            == 0
}

const COOKIE: &str = "sb_token";

async fn require_token(State(app): AppState, req: Request, next: Next) -> Response {
    let headers = req.headers();
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    // HTTP/2 can send the cookies in more than one header.
    let cookie = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == COOKIE)
        .map(|(_, v)| v);
    // Browsers send the cookie to each port of this host. Thus a page from
    // another port or site must not change anything with the cookie.
    let foreign = headers
        .get("sec-fetch-site")
        .is_some_and(|site| site != "same-origin");
    if bearer.is_none() && foreign && req.method() != axum::http::Method::GET {
        return (StatusCode::FORBIDDEN, "Cross-origin request refused.").into_response();
    }
    match bearer.or(cookie) {
        Some(given) if token_matches(given, &app.token) => next.run(req).await,
        _ => (StatusCode::UNAUTHORIZED, "Sign in with the access token.").into_response(),
    }
}

#[derive(Deserialize)]
struct Login {
    token: String,
}

/// Put the token in a cookie that scripts and other sites cannot read.
async fn login(
    State(app): AppState,
    headers: HeaderMap,
    Json(body): Json<Login>,
) -> Result<Response, ApiError> {
    if !token_matches(body.token.trim(), &app.token) {
        return Err((
            StatusCode::UNAUTHORIZED,
            "The token is not correct.".to_string(),
        ));
    }
    // Behind an HTTPS proxy, do not let the browser send the cookie on HTTP.
    let https = headers
        .get("x-forwarded-proto")
        .is_some_and(|p| p == "https");
    let cookie = format!(
        "{COOKIE}={}; Path=/; HttpOnly; SameSite=Strict; Max-Age=31536000{}",
        app.token,
        if https { "; Secure" } else { "" }
    );
    Ok(([(header::SET_COOKIE, cookie)], Json(json!({ "ok": true }))).into_response())
}

async fn list_sessions(State(app): AppState) -> Json<Value> {
    let sessions = tokio::task::spawn_blocking(move || app.store.list())
        .await
        .unwrap_or_default();
    Json(json!(sessions))
}

#[derive(Deserialize)]
struct SearchParams {
    q: String,
    /// Search the sessions of this agent only.
    agent: Option<Agent>,
}

/// Search the content of all sessions. Returns the best sessions first,
/// each with a snippet of the text that matches.
async fn search_sessions(
    State(app): AppState,
    Query(p): Query<SearchParams>,
) -> Result<Json<Value>, ApiError> {
    tokio::task::spawn_blocking(move || {
        let sessions = app.indexed.read().unwrap().clone();
        let updated = sessions
            .iter()
            .map(|(k, s)| (k.clone(), s.updated))
            .collect();
        let hits: Vec<Value> = app
            .search
            .query(&p.q, p.agent, &updated, 50)
            .into_iter()
            .filter_map(|hit| {
                let session = sessions.get(&hit.key)?;
                Some(json!({ "session": session, "snippet": hit.snippet }))
            })
            .collect();
        Json(json!({
            "hits": hits,
            "indexed": app.search.len(),
            "indexing": app.indexing.load(Ordering::Acquire),
        }))
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

#[derive(Deserialize)]
struct Limit {
    /// Return only the first `limit` events.
    limit: Option<usize>,
}

async fn get_session(
    State(app): AppState,
    Path((agent, id)): Path<(Agent, String)>,
    Query(q): Query<Limit>,
) -> Result<Json<Value>, ApiError> {
    tokio::task::spawn_blocking(move || {
        let session = app.store.find(agent, &id).ok_or_else(not_found)?;
        let mut events = parse::transcript(agent, &session.path)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        events.truncate(q.limit.unwrap_or(usize::MAX));
        Ok(Json(json!({ "session": session, "events": events })))
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
}

/// Git status of the session's directory. Only a known session's cwd is read.
async fn session_changes(
    State(app): AppState,
    Path((agent, id)): Path<(Agent, String)>,
) -> Result<Json<Value>, ApiError> {
    tokio::task::spawn_blocking(move || {
        let session = app.store.find(agent, &id).ok_or_else(not_found)?;
        let changes = changes::status(std::path::Path::new(&session.cwd)).map_err(bad)?;
        Ok(Json(json!(changes)))
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
}

#[derive(Deserialize)]
struct DiffQuery {
    /// Path relative to the repository root, from the status list.
    path: String,
}

async fn session_diff(
    State(app): AppState,
    Path((agent, id)): Path<(Agent, String)>,
    Query(q): Query<DiffQuery>,
) -> Result<Json<Value>, ApiError> {
    tokio::task::spawn_blocking(move || {
        let session = app.store.find(agent, &id).ok_or_else(not_found)?;
        let diff = changes::diff(std::path::Path::new(&session.cwd), &q.path).map_err(bad)?;
        Ok(Json(json!(diff)))
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
}

#[derive(Deserialize)]
struct Have {
    /// Number of events of the session that the client has.
    have: Option<usize>,
}

/// Watch the file of a saved session. Each message is `{from, events}`: the
/// events of the session from index `from` are now `events`. With this, a
/// client shows the work of an agent that runs in a different place, for
/// example in a terminal.
async fn session_events(
    State(app): AppState,
    Path((agent, id)): Path<(Agent, String)>,
    Query(q): Query<Have>,
) -> Result<Sse<impl Stream<Item = Result<SseEvent, Infallible>>>, ApiError> {
    let session = tokio::task::spawn_blocking(move || app.store.find(agent, &id))
        .await
        .ok()
        .flatten()
        .ok_or_else(not_found)?;
    type Stamp = Option<(Option<std::time::SystemTime>, u64)>;
    // The events that the client has. Not known before the first read.
    let known: Option<Vec<Value>> = None;
    let state = (session.path, None::<Stamp>, known, q.have);
    let stream = stream::unfold(
        state,
        move |(path, mut stamp, mut known, have)| async move {
            loop {
                let now: Stamp = std::fs::metadata(&path)
                    .ok()
                    .map(|m| (m.modified().ok(), m.len()));
                if stamp != Some(now) {
                    stamp = Some(now);
                    let file = path.clone();
                    let read = tokio::task::spawn_blocking(move || parse::transcript(agent, &file));
                    if let Ok(Ok(events)) = read.await {
                        let events: Vec<Value> = events.iter().map(|e| json!(e)).collect();
                        let (from, changed) = match &known {
                            Some(old) => {
                                let same =
                                    old.iter().zip(&events).take_while(|(a, b)| a == b).count();
                                (same, old.len() != same || events.len() != same)
                            }
                            // The first read. Send the events that the client
                            // does not have.
                            None => {
                                let have = have.unwrap_or(events.len());
                                (have.min(events.len()), have != events.len())
                            }
                        };
                        let message = json!({ "from": from, "events": &events[from..] });
                        known = Some(events);
                        if changed {
                            let sse = SseEvent::default().json_data(&message).ok()?;
                            return Some((Ok(sse), (path, stamp, known, have)));
                        }
                    }
                }
                tokio::time::sleep(WATCH_INTERVAL).await;
            }
        },
    );
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

async fn list_runs(State(app): AppState) -> Result<Json<Value>, ApiError> {
    tokio::task::spawn_blocking(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        let runs: Vec<Value> = app
            .runs
            .list()
            .into_iter()
            .map(|run| {
                let project = if std::time::Instant::now() < deadline {
                    app.store.project(&run.cwd)
                } else {
                    None
                };
                let mut value = json!(run);
                if let Some(project) = project {
                    value["project"] = json!(project);
                }
                value
            })
            .collect();
        Json(json!(runs))
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

#[derive(Deserialize)]
struct StartRun {
    agent: Agent,
    /// Session to continue. Without it, the run starts a new session.
    session_id: Option<String>,
    /// Work directory for a new session.
    cwd: Option<String>,
    prompt: String,
    #[serde(default)]
    mode: Mode,
    /// Model ID for the agent. Without it, the agent uses its default.
    #[serde(default)]
    model: Option<String>,
    /// Reasoning effort level for the agent. Without it, the agent uses its default.
    #[serde(default)]
    effort: Option<String>,
}

async fn start_run(
    State(app): AppState,
    Json(body): Json<StartRun>,
) -> Result<Json<Value>, ApiError> {
    let info = app.queues.start_manual(&app, body).await?;
    Ok(Json(json!(info)))
}

async fn prepare_run(
    app: Arc<App>,
    body: StartRun,
    queued_after: Option<u64>,
) -> Result<Start, ApiError> {
    if body.prompt.trim().is_empty() {
        return Err(bad("The prompt is empty."));
    }
    if let Some(model) = &body.model {
        runs::validate_model(model).map_err(bad)?;
    }
    if let Some(effort) = &body.effort {
        runs::validate_effort(body.agent, effort).map_err(bad)?;
    }
    let mut cwd = body.cwd.unwrap_or_default();
    let mut base = 0;
    if let Some(id) = body.session_id.clone() {
        // The ID becomes a command argument. It must not look like an option.
        if id.is_empty() || id.starts_with('-') {
            return Err(bad("The session ID is not valid."));
        }
        let agent = body.agent;
        let (session_cwd, count) = tokio::task::spawn_blocking(move || {
            let Some(session) = app.store.find(agent, &id) else {
                return queued_after
                    .and_then(|previous| app.runs.get(previous))
                    .and_then(|run| run.resume_fallback(agent, &id))
                    .ok_or_else(not_found);
            };
            let count = match parse::transcript(agent, &session.path) {
                Ok(events) => events.len(),
                Err(e) if queued_after.is_some() => {
                    return Err(bad(format!("Cannot read the transcript: {e}")));
                }
                Err(_) => 0,
            };
            Ok((session.cwd, count))
        })
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))??;
        base = count;
        if !session_cwd.is_empty() {
            cwd = session_cwd;
        }
    }
    if cwd.is_empty() {
        cwd = std::env::var("HOME").unwrap_or_default();
    }
    if let Some(home) = std::env::var_os("HOME") {
        cwd = dirs::normalize_cwd(&cwd, std::path::Path::new(&home));
    }
    if !std::path::Path::new(&cwd).is_dir() {
        return Err(bad(format!("The directory `{cwd}` does not exist.")));
    }
    Ok(Start {
        agent: body.agent,
        session_id: body.session_id,
        cwd,
        prompt: body.prompt,
        mode: body.mode,
        model: body.model,
        effort: body.effort,
        base,
    })
}

/// Server-sent events of one run. The event ID is the event index, so the
/// browser continues after the last event when it connects again.
async fn run_events(
    State(app): AppState,
    Path(id): Path<u64>,
    headers: HeaderMap,
) -> Result<Sse<impl Stream<Item = Result<SseEvent, Infallible>>>, ApiError> {
    let run = app.runs.get(id).ok_or_else(not_found)?;
    let start = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<usize>().ok())
        .map_or(0, |n| n.saturating_add(1));
    Ok(Sse::new(run_stream(run, start)).keep_alive(KeepAlive::default()))
}

fn run_stream(
    run: Arc<runs::Run>,
    start: usize,
) -> impl Stream<Item = Result<SseEvent, Infallible>> {
    let rx = run.subscribe();
    stream::unfold(
        (run, start, rx, false),
        |(run, index, mut rx, caught_up)| async move {
            loop {
                // Read the flag first: no events come after the run is finished.
                let finished = run.finished();
                if let Some(event) = run.event(index) {
                    let sse = SseEvent::default()
                        .id(index.to_string())
                        .json_data(&event)
                        .ok()?;
                    return Some((Ok(sse), (run, index + 1, rx, caught_up)));
                }
                // Separate transport event: older clients ignore it, and it consumes no event ID.
                if !caught_up {
                    let sse = SseEvent::default().event("caught_up").data("ready");
                    return Some((Ok(sse), (run, index, rx, true)));
                }
                if finished || rx.changed().await.is_err() {
                    return None;
                }
            }
        },
    )
}

async fn stop_run(State(app): AppState, Path(id): Path<u64>) -> Result<Json<Value>, ApiError> {
    app.queues.stop(&app.runs, id)?;
    Ok(Json(json!({ "ok": true })))
}

async fn get_config(State(app): AppState) -> Json<Value> {
    Json(json!(app.config.get()))
}

async fn update_config(
    State(app): AppState,
    Json(patch): Json<ConfigPatch>,
) -> Result<Json<Value>, ApiError> {
    let updated = app.config.update(patch).map_err(bad)?;
    Ok(Json(json!(updated)))
}

#[derive(Deserialize)]
struct DirsQuery {
    #[serde(default)]
    q: String,
}

async fn list_dirs(Query(params): Query<DirsQuery>) -> Result<Json<Value>, ApiError> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| bad("HOME is not set."))?;
    let query = params.q;
    let suggestions = tokio::task::spawn_blocking(move || dirs::suggest(&query, &home))
        .await
        .map_err(|e| bad(format!("Cannot read directories: {e}")))?;
    Ok(Json(json!(suggestions)))
}

async fn resolve_project(
    State(app): AppState,
    Query(params): Query<DirsQuery>,
) -> Result<Json<Value>, ApiError> {
    let trimmed = params.q.trim();
    if trimmed.is_empty() {
        return Ok(Json(json!(null)));
    }
    let cwd = match std::env::var_os("HOME") {
        Some(home) => dirs::normalize_cwd(trimmed, std::path::Path::new(&home)),
        None => trimmed.to_owned(),
    };
    let project = tokio::task::spawn_blocking(move || app.store.project(&cwd))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!(project)))
}
