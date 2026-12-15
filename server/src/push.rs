//! Web Push notifications for runs that need the user.
//!
//! Runs that Switchboard started send a `Notice` when they ask a question,
//! ask for an approval, fail, or finish. Each browser subscription has its
//! own preferences, which select the notices that it gets. Runs that were
//! restored at startup never send a notice.

use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Context;
use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;
use web_push::{
    ContentEncoding, HyperWebPushClient, PartialVapidSignatureBuilder, SubscriptionInfo,
    VapidSignatureBuilder, WebPushClient, WebPushError, WebPushMessage, WebPushMessageBuilder,
};

use crate::model::Agent;
use crate::{ApiError, App, AppState, bad};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Question,
    Approval,
    Failed,
    /// The run is done and ready for review.
    Review,
}

impl Category {
    fn label(self) -> &'static str {
        match self {
            Category::Question => "Question",
            Category::Approval => "Approval needed",
            Category::Failed => "Failed",
            Category::Review => "Done",
        }
    }
}

/// An event of a run that can make a notification.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub category: Category,
    pub run_id: u64,
    pub agent: Agent,
    pub session_id: Option<String>,
    /// First line of the prompt. Used only when the session has no title.
    pub prompt: String,
    /// One short line, for example the question or the exit status.
    pub summary: String,
}

impl Notice {
    /// Same format as the session keys of the web app.
    pub fn key(&self) -> String {
        match &self.session_id {
            Some(id) => format!("{}:{id}", agent_name(self.agent)),
            None => format!("run:{}", self.run_id),
        }
    }

    /// Same format as the chat links of the web app.
    fn url(&self) -> String {
        match &self.session_id {
            Some(id) => format!("/chat?agent={}&id={}", agent_name(self.agent), encode(id)),
            None => format!("/chat?run={}", self.run_id),
        }
    }

    /// The push payload. It never holds the full prompt or tool output.
    fn payload(&self, title: &str) -> Value {
        let body = match self.summary.trim() {
            "" => self.category.label().to_string(),
            summary => format!("{}: {}", self.category.label(), truncate(summary, MAX_BODY)),
        };
        json!({
            "title": truncate(title, MAX_TITLE),
            "body": body,
            "url": self.url(),
            "tag": self.key(),
        })
    }
}

const MAX_TITLE: usize = 60;
const MAX_BODY: usize = 100;
/// Limits that keep the preferences file small.
const MAX_SUBSCRIPTIONS: usize = 50;
const MAX_KEYS: usize = 500;
const SEND_TIMEOUT: Duration = Duration::from_secs(15);

fn agent_name(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "claude",
        Agent::Codex => "codex",
        Agent::Agy => "agy",
    }
}

/// Percent-encode a URL query value.
fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The first line, cut to `max` characters.
pub fn truncate(s: &str, max: usize) -> String {
    let line = s
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    let mut out: String = line.chars().take(max).collect();
    if out.len() < line.len() {
        out.pop();
        out.push('…');
    }
    out
}

/// Quiet hours in local time, as `HH:MM`. The end is not included.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Quiet {
    pub start: String,
    pub end: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Prefs {
    /// Categories that notify for each session.
    pub categories: Vec<Category>,
    /// Session keys that never notify.
    pub muted: Vec<String>,
    /// Session keys that notify for each category.
    pub followed: Vec<String>,
    pub quiet: Option<Quiet>,
    /// Minutes east of UTC on the client, for the quiet hours.
    pub utc_offset: i32,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            categories: vec![Category::Question, Category::Approval, Category::Failed],
            muted: Vec::new(),
            followed: Vec::new(),
            quiet: None,
            utc_offset: 0,
        }
    }
}

/// Minutes after midnight of `HH:MM`.
fn minutes(hhmm: &str) -> Option<i64> {
    let (h, m) = hhmm.split_once(':')?;
    let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)
}

impl Prefs {
    fn validate(&self) -> Result<(), String> {
        if self.muted.len() > MAX_KEYS || self.followed.len() > MAX_KEYS {
            return Err("Too many sessions in the notification settings.".into());
        }
        if !(-16 * 60..=16 * 60).contains(&self.utc_offset) {
            return Err("The time zone offset is not valid.".into());
        }
        if let Some(q) = &self.quiet
            && (minutes(&q.start).is_none() || minutes(&q.end).is_none())
        {
            return Err("Quiet hours must use the format HH:MM.".into());
        }
        Ok(())
    }

    fn is_quiet(&self, now: u64) -> bool {
        let Some(q) = &self.quiet else { return false };
        let (Some(start), Some(end)) = (minutes(&q.start), minutes(&q.end)) else {
            return false;
        };
        let local = (now as i64 / 60 + self.utc_offset as i64).rem_euclid(24 * 60);
        if start <= end {
            start <= local && local < end
        } else {
            local >= start || local < end
        }
    }

    /// Mute wins, then quiet hours, then a followed session, then the category.
    pub fn wants(&self, category: Category, key: &str, now: u64) -> bool {
        if self.muted.iter().any(|k| k == key) || self.is_quiet(now) {
            return false;
        }
        self.followed.iter().any(|k| k == key) || self.categories.contains(&category)
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Keys {
    pub p256dh: String,
    pub auth: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Subscription {
    pub endpoint: String,
    pub keys: Keys,
    #[serde(default)]
    pub prefs: Prefs,
}

/// Subscriptions in `push.json` and the VAPID key in `vapid.key`.
pub struct Push {
    path: PathBuf,
    key_path: PathBuf,
    subscriptions: Mutex<Vec<Subscription>>,
    /// Made on first use.
    key: Mutex<Option<PartialVapidSignatureBuilder>>,
}

impl Push {
    pub fn open(dir: PathBuf) -> anyhow::Result<Self> {
        let path = dir.join("push.json");
        let subscriptions = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text)
                .with_context(|| format!("parse push subscriptions {}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e).with_context(|| format!("read {}", path.display())),
        };
        Ok(Self {
            path,
            key_path: dir.join("vapid.key"),
            subscriptions: Mutex::new(subscriptions),
            key: Mutex::new(None),
        })
    }

    /// The VAPID key. Read it, or make it on the first call.
    fn key(&self) -> anyhow::Result<PartialVapidSignatureBuilder> {
        let mut guard = self.key.lock().unwrap();
        if let Some(key) = &*guard {
            return Ok(key.clone());
        }
        let key = match std::fs::read_to_string(&self.key_path) {
            Ok(text) => VapidSignatureBuilder::from_base64_no_sub(text.trim())
                .map_err(|e| anyhow::anyhow!("read {}: {e}", self.key_path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let (encoded, key) = new_key()?;
                if let Some(dir) = self.key_path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                // Mode 600, so that no other user can read the private key.
                std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&self.key_path)?
                    .write_all(encoded.as_bytes())?;
                key
            }
            Err(e) => return Err(e).with_context(|| format!("read {}", self.key_path.display())),
        };
        *guard = Some(key.clone());
        Ok(key)
    }

    pub fn public_key(&self) -> anyhow::Result<String> {
        Ok(base64url(&self.key()?.get_public_key()))
    }

    pub fn list(&self) -> Vec<Subscription> {
        self.subscriptions.lock().unwrap().clone()
    }

    /// Add a subscription, or replace the one with the same endpoint.
    pub fn save(&self, sub: Subscription) -> Result<(), String> {
        if !sub.endpoint.starts_with("https://") || sub.endpoint.len() > 2048 {
            return Err("The push endpoint must be an HTTPS URL.".into());
        }
        if sub.keys.p256dh.is_empty() || sub.keys.auth.is_empty() {
            return Err("The subscription has no keys.".into());
        }
        sub.prefs.validate()?;
        let mut subs = self.subscriptions.lock().unwrap();
        let mut next = subs.clone();
        match next.iter().position(|s| s.endpoint == sub.endpoint) {
            Some(i) => next[i] = sub,
            None if next.len() >= MAX_SUBSCRIPTIONS => {
                return Err("Too many push subscriptions.".into());
            }
            None => next.push(sub),
        }
        crate::config::write_atomic(&self.path, &next)
            .map_err(|e| format!("Cannot save push subscriptions: {e}"))?;
        *subs = next;
        Ok(())
    }

    pub fn remove(&self, endpoint: &str) -> Result<(), String> {
        let mut subs = self.subscriptions.lock().unwrap();
        if !subs.iter().any(|s| s.endpoint == endpoint) {
            return Ok(());
        }
        let next: Vec<_> = subs
            .iter()
            .filter(|s| s.endpoint != endpoint)
            .cloned()
            .collect();
        crate::config::write_atomic(&self.path, &next)
            .map_err(|e| format!("Cannot save push subscriptions: {e}"))?;
        *subs = next;
        Ok(())
    }

    /// The subscriptions that want this notice.
    pub fn targets(&self, notice: &Notice, now: u64) -> Vec<Subscription> {
        let key = notice.key();
        self.list()
            .into_iter()
            .filter(|s| s.prefs.wants(notice.category, &key, now))
            .collect()
    }
}

/// A new P-256 private key from random bytes, as base64url.
fn new_key() -> anyhow::Result<(String, PartialVapidSignatureBuilder)> {
    let mut urandom = std::fs::File::open("/dev/urandom")?;
    // Almost each 32-byte value is a valid scalar. Try again if it is not.
    for _ in 0..8 {
        let mut bytes = [0u8; 32];
        urandom.read_exact(&mut bytes)?;
        let encoded = base64url(&bytes);
        if let Ok(key) = VapidSignatureBuilder::from_base64_no_sub(&encoded) {
            return Ok((encoded, key));
        }
    }
    anyhow::bail!("cannot make a VAPID key")
}

fn base64url(bytes: &[u8]) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Send each notice to the subscriptions that want it.
pub async fn worker(app: Arc<App>, mut notices: UnboundedReceiver<Notice>) {
    let client = HyperWebPushClient::new();
    while let Some(notice) = notices.recv().await {
        let targets = app.push.targets(&notice, now());
        if targets.is_empty() {
            continue;
        }
        let key = match app.push.key() {
            Ok(key) => key,
            Err(e) => {
                eprintln!("push: {e:#}");
                continue;
            }
        };
        let lookup = app.clone();
        let (agent, session) = (notice.agent, notice.session_id.clone());
        let title = tokio::task::spawn_blocking(move || {
            session.and_then(|id| lookup.store.find(agent, &id).map(|s| s.title))
        })
        .await
        .ok()
        .flatten()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| notice.prompt.clone());
        let payload = notice.payload(&title).to_string();
        for sub in targets {
            match send(&client, &key, &sub, payload.as_bytes()).await {
                Ok(()) => {}
                // The browser dropped the subscription.
                Err(WebPushError::EndpointNotValid(_) | WebPushError::EndpointNotFound(_)) => {
                    let _ = app.push.remove(&sub.endpoint);
                }
                Err(e) => eprintln!("push: {e}"),
            }
        }
    }
}

/// Encrypt the payload for the subscription and sign it with the VAPID key.
fn message(
    key: &PartialVapidSignatureBuilder,
    sub: &Subscription,
    payload: &[u8],
) -> Result<WebPushMessage, WebPushError> {
    let info = SubscriptionInfo::new(&sub.endpoint, &sub.keys.p256dh, &sub.keys.auth);
    let mut message = WebPushMessageBuilder::new(&info);
    message.set_payload(ContentEncoding::Aes128Gcm, payload);
    message.set_ttl(24 * 60 * 60);
    message.set_vapid_signature(key.clone().add_sub_info(&info).build()?);
    message.build()
}

async fn send(
    client: &HyperWebPushClient,
    key: &PartialVapidSignatureBuilder,
    sub: &Subscription,
    payload: &[u8],
) -> Result<(), WebPushError> {
    let message = message(key, sub, payload)?;
    tokio::time::timeout(SEND_TIMEOUT, client.send(message))
        .await
        .unwrap_or(Err(WebPushError::Unspecified))
}

pub async fn public_key(State(app): AppState) -> Result<Json<Value>, ApiError> {
    let key = app
        .push
        .public_key()
        .map_err(|e| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "public_key": key })))
}

pub async fn subscribe(
    State(app): AppState,
    Json(sub): Json<Subscription>,
) -> Result<Json<Value>, ApiError> {
    app.push.save(sub).map_err(bad)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct Unsubscribe {
    endpoint: String,
}

pub async fn unsubscribe(
    State(app): AppState,
    Json(body): Json<Unsubscribe>,
) -> Result<Json<Value>, ApiError> {
    app.push.remove(&body.endpoint).map_err(bad)?;
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(category: Category) -> Notice {
        Notice {
            category,
            run_id: 3,
            agent: Agent::Claude,
            session_id: Some("s 1".into()),
            prompt: "Fix the build".into(),
            summary: "Which database?\nmore".into(),
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("switchboard-push-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn sub(endpoint: &str, prefs: Prefs) -> Subscription {
        Subscription {
            endpoint: endpoint.into(),
            keys: Keys {
                p256dh: "p".into(),
                auth: "a".into(),
            },
            prefs,
        }
    }

    #[test]
    fn default_categories_skip_done() {
        let prefs = Prefs::default();
        for c in [Category::Question, Category::Approval, Category::Failed] {
            assert!(prefs.wants(c, "claude:s", 0));
        }
        assert!(!prefs.wants(Category::Review, "claude:s", 0));
    }

    #[test]
    fn mute_and_follow_override_categories() {
        let prefs = Prefs {
            categories: vec![Category::Failed],
            muted: vec!["claude:m".into()],
            followed: vec!["claude:f".into(), "claude:m".into()],
            ..Prefs::default()
        };
        assert!(!prefs.wants(Category::Failed, "claude:m", 0));
        assert!(prefs.wants(Category::Review, "claude:f", 0));
        assert!(prefs.wants(Category::Failed, "codex:x", 0));
        assert!(!prefs.wants(Category::Question, "codex:x", 0));
    }

    #[test]
    fn quiet_hours_use_client_offset_and_wrap_midnight() {
        let at = |h: u64, m: u64| h * 3600 + m * 60;
        let mut prefs = Prefs {
            quiet: Some(Quiet {
                start: "22:00".into(),
                end: "07:00".into(),
            }),
            followed: vec!["claude:f".into()],
            ..Prefs::default()
        };
        assert!(!prefs.wants(Category::Failed, "k", at(23, 0)));
        assert!(!prefs.wants(Category::Failed, "k", at(6, 59)));
        // Quiet hours also hold back followed sessions.
        assert!(!prefs.wants(Category::Review, "claude:f", at(2, 0)));
        assert!(prefs.wants(Category::Failed, "k", at(7, 0)));
        assert!(prefs.wants(Category::Failed, "k", at(21, 59)));
        // 23:00 UTC is 18:00 at UTC-5.
        prefs.utc_offset = -300;
        assert!(prefs.wants(Category::Failed, "k", at(23, 0)));
        // 05:00 UTC is 00:00 at UTC-5.
        assert!(!prefs.wants(Category::Failed, "k", at(5, 0)));
        prefs.quiet = Some(Quiet {
            start: "09:00".into(),
            end: "17:00".into(),
        });
        prefs.utc_offset = 0;
        assert!(!prefs.wants(Category::Failed, "k", at(12, 0)));
        assert!(prefs.wants(Category::Failed, "k", at(17, 0)));
        // The same start and end means no quiet hours.
        prefs.quiet = Some(Quiet {
            start: "09:00".into(),
            end: "09:00".into(),
        });
        assert!(prefs.wants(Category::Failed, "k", at(9, 0)));
    }

    #[test]
    fn payload_has_title_category_and_deep_link_only() {
        let long = "word ".repeat(40);
        let mut n = notice(Category::Question);
        n.summary = format!("Which database?\n{long}");
        let p = n.payload(&long);
        assert_eq!(p["body"], "Question: Which database?");
        assert_eq!(p["title"].as_str().unwrap().chars().count(), MAX_TITLE);
        assert_eq!(p["url"], "/chat?agent=claude&id=s%201");
        assert_eq!(p["tag"], "claude:s 1");
        n.summary = String::new();
        n.session_id = None;
        let p = n.payload("t");
        assert_eq!(p["body"], "Question");
        assert_eq!(p["url"], "/chat?run=3");
        assert!(!p.to_string().contains("Fix the build"));
    }

    #[test]
    fn subscriptions_are_saved_replaced_and_removed() {
        let dir = temp_dir("store");
        let push = Push::open(dir.clone()).unwrap();
        assert!(push.save(sub("http://x", Prefs::default())).is_err());
        let bad_quiet = Prefs {
            quiet: Some(Quiet {
                start: "25:00".into(),
                end: "07:00".into(),
            }),
            ..Prefs::default()
        };
        assert!(push.save(sub("https://a", bad_quiet)).is_err());
        push.save(sub("https://a", Prefs::default())).unwrap();
        push.save(sub("https://b", Prefs::default())).unwrap();
        let muted = Prefs {
            muted: vec!["claude:s 1".into()],
            ..Prefs::default()
        };
        push.save(sub("https://a", muted.clone())).unwrap();

        let push = Push::open(dir.clone()).unwrap();
        let list = push.list();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].prefs, muted);
        let targets = push.targets(&notice(Category::Question), 0);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].endpoint, "https://b");

        push.remove("https://b").unwrap();
        assert!(Push::open(dir.clone()).unwrap().list().len() == 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn vapid_key_is_made_once_with_private_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("key");
        let first = Push::open(dir.clone()).unwrap().public_key().unwrap();
        // An uncompressed P-256 point: 65 bytes, 87 base64url characters.
        assert_eq!(first.len(), 87);
        assert!(first.starts_with('B'));
        let mode = std::fs::metadata(dir.join("vapid.key"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        let again = Push::open(dir.clone()).unwrap().public_key().unwrap();
        assert_eq!(first, again);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Builds the request only. Nothing is sent.
    #[test]
    fn message_is_encrypted_and_signed() {
        let (_, key) = new_key().unwrap();
        // A browser subscription from the web-push crate's examples.
        let sub = Subscription {
            endpoint: "https://push.example/send/abc".into(),
            keys: Keys {
                p256dh: "BLMbF9ffKBiWQLCKvTHb6LO8Nb6dcUh6TItC455vu2kElga6PQvUmaFyCdykxY2nOSSL3yKgfbmFLRTUaGv4yV8".into(),
                auth: "xS03Fi5ErfTNH_l9WHE9Ig".into(),
            },
            prefs: Prefs::default(),
        };
        let plain = br#"{"title":"t"}"#;
        let m = message(&key, &sub, plain).unwrap();
        let payload = m.payload.unwrap();
        assert!(payload.content.len() > plain.len());
        assert!(!payload.content.windows(plain.len()).any(|w| w == plain));
        let auth = payload
            .crypto_headers
            .iter()
            .find(|(k, _)| *k == "Authorization")
            .map(|(_, v)| v.clone())
            .unwrap();
        assert!(auth.starts_with("vapid t="));
        assert!(auth.contains(&format!("k={}", base64url(&key.get_public_key()))));
    }

    #[test]
    fn base64url_has_no_padding() {
        assert_eq!(base64url(b"f"), "Zg");
        assert_eq!(base64url(b"fo"), "Zm8");
        assert_eq!(base64url(b"foo"), "Zm9v");
        assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
    }
}
