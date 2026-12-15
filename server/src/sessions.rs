//! Find the saved sessions of each agent. Read-only.
//!
//! - Claude Code: `<home>/projects/<dir>/<id>.jsonl`
//! - Codex: `<home>/sessions/YYYY/MM/DD/rollout-*-<id>.jsonl`
//! - agy: `<home>/brain/<id>/.system_generated/logs/transcript.jsonl`

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use serde_json::Value;

use crate::model::{Activity, Agent, ModelInfo, flatten};
use crate::parse::claude::prompt_text;
use crate::parse::{activity, model_info};
use crate::projects::{Project, Projects};

#[derive(Clone, Debug, Serialize)]
pub struct Session {
    pub agent: Agent,
    pub id: String,
    pub title: String,
    pub cwd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<Project>,
    #[serde(flatten)]
    pub model_info: Option<ModelInfo>,
    /// Usage, current tool, and pending question from the end of the file.
    #[serde(flatten)]
    pub activity: Activity,
    /// The newest assistant text, on one short line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_answer: Option<String>,
    /// Last change, in seconds since the Unix epoch.
    pub updated: u64,
    #[serde(skip)]
    pub path: PathBuf,
}

pub struct Homes {
    pub claude: PathBuf,
    pub codex: PathBuf,
    pub agy: PathBuf,
}

impl Homes {
    /// Use the same environment variables as the agents.
    pub fn from_env() -> Homes {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let dir = |var: &str, default: &str| {
            std::env::var_os(var)
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(default))
        };
        Homes {
            claude: dir("CLAUDE_CONFIG_DIR", ".claude"),
            codex: dir("CODEX_HOME", ".codex"),
            agy: dir("AGY_HOME", ".gemini/antigravity-cli"),
        }
    }
}

/// File (mtime, size) and the metadata that was read from the file.
type Cached = (u64, u64, Option<Session>);

pub struct Store {
    homes: Homes,
    /// Metadata by file path. An entry is valid while (mtime, size) is the same.
    cache: Mutex<HashMap<PathBuf, Cached>>,
    projects: Projects,
}

const HEAD: u64 = 512 * 1024;
const TAIL: u64 = 128 * 1024;
const PROJECT_BUDGET: Duration = Duration::from_secs(1);

impl Store {
    pub fn new(homes: Homes) -> Store {
        Store {
            homes,
            cache: Mutex::new(HashMap::new()),
            projects: Projects::default(),
        }
    }

    /// All sessions, newest first.
    pub fn list(&self) -> Vec<Session> {
        let mut out = self.scan();
        out.sort_by_key(|s| std::cmp::Reverse(s.updated));
        // Branches can change independently of transcripts. Prioritize recent
        // directories on a cold cache; later polls fill in any remaining misses.
        let deadline = Instant::now() + PROJECT_BUDGET;
        let mut projects = HashMap::new();
        for session in &mut out {
            session.project = projects
                .entry(session.cwd.as_str())
                .or_insert_with(|| self.projects.get(&session.cwd, deadline))
                .clone();
        }
        out
    }

    pub fn project(&self, cwd: &str) -> Option<Project> {
        self.projects.get(cwd, Instant::now() + PROJECT_BUDGET)
    }

    pub fn find(&self, agent: Agent, id: &str) -> Option<Session> {
        let mut session = self
            .scan()
            .into_iter()
            .filter(|s| s.agent == agent && s.id == id)
            .max_by_key(|s| s.updated)?;
        session.project = self.project(&session.cwd);
        Some(session)
    }

    fn scan(&self) -> Vec<Session> {
        let codex_names = codex_names(&self.homes.codex);
        let agy_rows = agy_rows(&self.homes.agy);
        let mut files: Vec<(Agent, PathBuf)> = Vec::new();
        for dir in subdirs(&self.homes.claude.join("projects")) {
            files.extend(jsonl_files(&dir).into_iter().map(|p| (Agent::Claude, p)));
        }
        let mut stack = vec![self.homes.codex.join("sessions")];
        while let Some(dir) = stack.pop() {
            files.extend(jsonl_files(&dir).into_iter().map(|p| (Agent::Codex, p)));
            stack.extend(subdirs(&dir));
        }
        for dir in subdirs(&self.homes.agy.join("brain")) {
            let p = dir.join(".system_generated/logs/transcript.jsonl");
            files.push((Agent::Agy, p));
        }

        let mut cache = self.cache.lock().unwrap();
        let mut out = Vec::new();
        for (agent, path) in files {
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            let hit = cache
                .get(&path)
                .filter(|(m, s, _)| (*m, *s) == (mtime, meta.len()));
            let session = match hit {
                Some((_, _, session)) => session.clone(),
                None => {
                    let session = match agent {
                        Agent::Claude => read_claude(&path),
                        Agent::Codex => read_codex(&path),
                        Agent::Agy => read_agy(&path),
                    }
                    .map(|mut s| {
                        s.updated = mtime;
                        s
                    });
                    cache.insert(path.clone(), (mtime, meta.len(), session.clone()));
                    session
                }
            };
            let Some(mut session) = session else { continue };
            // Names from the agent's own index are better than the first prompt.
            match agent {
                Agent::Codex => {
                    if let Some(name) = codex_names.get(&session.id) {
                        session.title = name.clone();
                    }
                }
                Agent::Agy => match agy_rows.get(&session.id) {
                    Some(row) if row.nested => continue,
                    Some(row) => {
                        if !row.title.is_empty() {
                            session.title = row.title.clone();
                        }
                        session.cwd = row.cwd.clone();
                    }
                    None => {}
                },
                Agent::Claude => {}
            }
            out.push(session);
        }
        out
    }
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    entries(dir).into_iter().filter(|p| p.is_dir()).collect()
}

fn jsonl_files(dir: &Path) -> Vec<PathBuf> {
    entries(dir)
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .collect()
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

/// Parse the complete JSON lines in the first `max` bytes of a file.
fn head(path: &Path, max: u64) -> Vec<Value> {
    let mut buf = Vec::new();
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    let _ = file.take(max).read_to_end(&mut buf);
    json_lines(&buf)
}

/// Parse the complete JSON lines in the last `max` bytes of a file.
fn tail(path: &Path, max: u64) -> Vec<Value> {
    let mut buf = Vec::new();
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let len = file.metadata().map_or(0, |m| m.len());
    let _ = file.seek(SeekFrom::Start(len.saturating_sub(max)));
    let _ = file.read_to_end(&mut buf);
    json_lines(&buf)
}

/// A long tool result can push the last turn context out of the normal tail.
/// Walk complete lines backwards, growing the window only for oversized lines.
fn latest_model(agent: Agent, path: &Path) -> Option<ModelInfo> {
    let mut file = File::open(path).ok()?;
    let mut end = file.metadata().ok()?.len();
    let mut window = TAIL;
    let mut buf = Vec::new();
    while end > 0 {
        let start = end.saturating_sub(window);
        file.seek(SeekFrom::Start(start)).ok()?;
        buf.resize((end - start) as usize, 0);
        file.read_exact(&mut buf).ok()?;
        let offset = if start == 0 {
            0
        } else if let Some(newline) = buf.iter().position(|&b| b == b'\n') {
            newline + 1
        } else {
            window *= 2;
            continue;
        };
        for line in buf[offset..].rsplit(|&b| b == b'\n') {
            if let Ok(value) = serde_json::from_slice(line)
                && let Some(info) = model_info(agent, &value)
            {
                return Some(info);
            }
        }
        if start + offset as u64 == end {
            window *= 2;
        } else {
            end = start + offset as u64;
            window = TAIL;
        }
    }
    None
}

/// Lines that are cut off at the start or the end do not parse, and are dropped.
fn json_lines(buf: &[u8]) -> Vec<Value> {
    buf.split(|b| *b == b'\n')
        .filter_map(|l| serde_json::from_slice(l).ok())
        .collect()
}

/// Make a one-line title from a prompt.
fn title_from(text: &str) -> String {
    let line = text.trim().lines().next().unwrap_or("").trim();
    let mut title: String = line.chars().take(100).collect();
    if title.len() < line.len() {
        title.push('…');
    }
    title
}

fn read_claude(path: &Path) -> Option<Session> {
    let id = path.file_stem()?.to_str()?.to_string();
    let mut cwd = None;
    let mut prompt = None;
    for v in head(path, HEAD) {
        if cwd.is_none() {
            cwd = v["cwd"].as_str().map(str::to_string);
        }
        if prompt.is_none()
            && v["type"] == "user"
            && v["isMeta"] != true
            && v["isSidechain"] != true
        {
            let text = match &v["message"]["content"] {
                Value::String(s) => s.clone(),
                Value::Array(parts) => parts
                    .iter()
                    .filter(|p| p["type"] == "text")
                    .filter_map(|p| p["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => String::new(),
            };
            prompt = prompt_text(&text);
        }
        if cwd.is_some() && prompt.is_some() {
            break;
        }
    }
    let end = tail(path, TAIL);
    let named = end.iter().rev().find_map(|v| {
        v["customTitle"]
            .as_str()
            .or(v["aiTitle"].as_str())
            .map(str::to_string)
    });
    // A file with no prompt and no title is not a session that you can resume.
    let title = named.or(prompt.map(|p| title_from(&p)))?;
    let (activity, last_answer) = activity(Agent::Claude, &end);
    Some(Session {
        agent: Agent::Claude,
        model_info: latest_model(Agent::Claude, path),
        activity,
        last_answer,
        id,
        title,
        cwd: cwd.unwrap_or_default(),
        project: None,
        updated: 0,
        path: path.to_path_buf(),
    })
}

fn read_codex(path: &Path) -> Option<Session> {
    let lines = head(path, HEAD);
    let meta = lines.iter().find(|v| v["type"] == "session_meta")?;
    let meta = &meta["payload"];
    // Threads that Codex started for a sub-agent are not user sessions.
    if meta["thread_source"].as_str().is_some_and(|s| s != "user") {
        return None;
    }
    let prompt = lines.iter().find_map(|v| {
        let p = &v["payload"];
        if p["item"]["type"] == "UserMessage" {
            Some(flatten(&p["item"]["content"]))
        } else if p["type"] == "user_message" {
            p["message"].as_str().map(str::to_string)
        } else {
            None
        }
    });
    let (activity, last_answer) = activity(Agent::Codex, &tail(path, TAIL));
    Some(Session {
        agent: Agent::Codex,
        model_info: latest_model(Agent::Codex, path),
        activity,
        last_answer,
        id: meta["id"].as_str()?.to_string(),
        title: prompt.map_or("(no prompt)".to_string(), |p| title_from(&p)),
        cwd: meta["cwd"].as_str().unwrap_or_default().to_string(),
        project: None,
        updated: 0,
        path: path.to_path_buf(),
    })
}

fn read_agy(path: &Path) -> Option<Session> {
    // .../brain/<id>/.system_generated/logs/transcript.jsonl
    let id = path.ancestors().nth(3)?.file_name()?.to_str()?.to_string();
    let prompt = head(path, HEAD)
        .into_iter()
        .find(|v| v["type"] == "USER_INPUT")
        .and_then(|v| v["content"].as_str().map(str::to_string))?;
    let text = prompt
        .split_once("<USER_REQUEST>")
        .and_then(|(_, rest)| rest.split_once("</USER_REQUEST>"))
        .map_or(prompt.as_str(), |(inner, _)| inner);
    let (activity, last_answer) = activity(Agent::Agy, &tail(path, TAIL));
    Some(Session {
        agent: Agent::Agy,
        model_info: latest_model(Agent::Agy, path),
        activity,
        last_answer,
        id,
        title: title_from(text),
        cwd: String::new(),
        project: None,
        updated: 0,
        path: path.to_path_buf(),
    })
}

/// Thread names from `<codex home>/session_index.jsonl`. Later lines win.
fn codex_names(home: &Path) -> HashMap<String, String> {
    let Ok(buf) = fs::read(home.join("session_index.jsonl")) else {
        return HashMap::new();
    };
    json_lines(&buf)
        .into_iter()
        .filter_map(|v| {
            Some((
                v["id"].as_str()?.to_string(),
                v["thread_name"].as_str()?.to_string(),
            ))
        })
        .filter(|(_, name)| !name.trim().is_empty())
        .collect()
}

/// Convert a `file://` URI to a path. Decodes `%20` and other escapes.
fn file_uri_path(uri: &str) -> String {
    let path = uri
        .trim_start_matches("file://")
        .trim_start_matches("localhost");
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok());
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(byte) if bytes[i] == b'%' => {
                out.push(byte);
                i += 3;
            }
            _ => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

struct AgyRow {
    title: String,
    cwd: String,
    /// True for a conversation that another conversation started.
    nested: bool,
}

/// Titles and work directories from `<agy home>/conversation_summaries.db`.
fn agy_rows(home: &Path) -> HashMap<String, AgyRow> {
    let read = || -> rusqlite::Result<HashMap<String, AgyRow>> {
        let conn = Connection::open_with_flags(
            home.join("conversation_summaries.db"),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.busy_timeout(std::time::Duration::from_millis(500))?;
        let mut stmt = conn.prepare(
            "SELECT conversation_id, title, workspace_uris, nesting_depth FROM conversation_summaries",
        )?;
        let rows = stmt.query_map([], |r| {
            let uris: String = r.get(2)?;
            let cwd = serde_json::from_str::<Vec<String>>(&uris)
                .ok()
                .and_then(|list| list.into_iter().next())
                .map(|uri| file_uri_path(&uri))
                .unwrap_or_default();
            let row = AgyRow {
                title: r.get(1)?,
                cwd,
                nested: r.get::<_, i64>(3)? > 0,
            };
            Ok((r.get::<_, String>(0)?, row))
        })?;
        rows.collect()
    };
    read().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_file_uris() {
        assert_eq!(file_uri_path("file:///tmp/my%20app"), "/tmp/my app");
        assert_eq!(file_uri_path("file:///tmp/100%"), "/tmp/100%");
    }

    #[test]
    fn latest_turn_wins_even_before_large_output_and_incomplete_lines() {
        let path = std::env::temp_dir().join(format!("switchboard-model-{}", std::process::id()));
        let output = "x".repeat(TAIL as usize * 3);
        fs::write(
            &path,
            format!(
                r#"{{"type":"turn_context","payload":{{"model":"old","effort":"high"}}}}
{{"type":"turn_context","payload":{{"model":"new","collaboration_mode":{{"settings":{{"reasoning_effort":"low"}}}}}}}}
{{"type":"response_item","payload":{{"output":"{output}"}}}}
{{"type":"turn_context","payload":"#
            ),
        )
        .unwrap();
        let session = latest_model(Agent::Codex, &path).unwrap();
        assert_eq!(session.model, "new");
        assert_eq!(session.effort.as_deref(), Some("low"));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn finds_sessions_of_each_agent() {
        let root = std::env::temp_dir().join(format!("switchboard-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let write = |rel: &str, text: &str| {
            let p = root.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        };
        write(
            "claude/projects/-tmp-app/11111111-aaaa.jsonl",
            concat!(
                r#"{"type":"user","cwd":"/tmp/app","message":{"content":"fix the login bug"}}"#,
                "\n",
                r#"{"type":"assistant","perTurnEffort":"medium","message":{"model":"claude-main"}}"#,
                "\n",
                r#"{"type":"assistant","message":{"model":"<synthetic>"}}"#,
                "\n",
                r#"{"type":"assistant","isSidechain":true,"message":{"model":"other"}}"#,
                "\n",
                r#"{"type":"ai-title","aiTitle":"Login bug fix"}"#,
                "\n"
            ),
        );
        write(
            "codex/sessions/2026/12/01/rollout-x-22222222.jsonl",
            concat!(
                r#"{"type":"session_meta","payload":{"id":"22222222","cwd":"/tmp/api","thread_source":"user"}}"#,
                "\n",
                r#"{"type":"event_msg","payload":{"type":"user_message","message":"add a test"}}"#,
                "\n",
                r#"{"type":"turn_context","payload":{"model":"test","effort":"high"}}"#,
                "\n",
                r#"{"type":"turn_context","payload":{"model":"provider/current"}}"#,
                "\n"
            ),
        );
        write(
            "agy/brain/33333333/.system_generated/logs/transcript.jsonl",
            concat!(
                r#"{"step_index":0,"type":"USER_INPUT","content":"<USER_REQUEST>\ncommit and push\n</USER_REQUEST>"}"#,
                "\n",
                r#"{"type":"PLANNER_RESPONSE","model":"gemini-test-high"}"#,
                "\n"
            ),
        );
        let store = Store::new(Homes {
            claude: root.join("claude"),
            codex: root.join("codex"),
            agy: root.join("agy"),
        });
        for (agent, model, effort) in [
            (Agent::Claude, "claude-main", Some("medium")),
            (Agent::Codex, "provider/current", None),
            (Agent::Agy, "gemini-test", Some("high")),
        ] {
            let session = store.list().into_iter().find(|s| s.agent == agent).unwrap();
            let json = serde_json::to_value(session).unwrap();
            assert_eq!(json["model"], model);
            assert_eq!(json["effort"].as_str(), effort);
            if agent == Agent::Agy {
                assert!(json.get("project").is_none());
            } else {
                assert!(json["project"]["root"].is_string());
            }
        }
        let mut found: Vec<_> = store
            .list()
            .into_iter()
            .map(|s| (s.agent, s.id, s.title, s.cwd))
            .collect();
        found.sort_by(|a, b| a.1.cmp(&b.1));
        assert_eq!(
            found,
            vec![
                (
                    Agent::Claude,
                    "11111111-aaaa".into(),
                    "Login bug fix".into(),
                    "/tmp/app".into()
                ),
                (
                    Agent::Codex,
                    "22222222".into(),
                    "add a test".into(),
                    "/tmp/api".into()
                ),
                (
                    Agent::Agy,
                    "33333333".into(),
                    "commit and push".into(),
                    String::new()
                ),
            ]
        );
        fs::remove_dir_all(&root).unwrap();
    }
}
