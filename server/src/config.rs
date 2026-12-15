//! User preferences persisted on the server as JSON.

use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Context;
use serde::{Deserialize, Serialize};

/// Valid theme identifiers: `"system"` plus the built-in mnemoloom themes.
pub const VALID_THEMES: &[&str] = &[
    "system",
    "gruvbox-dark",
    "gruvbox-light",
    "nord",
    "one-dark",
    "catppuccin-mocha",
    "catppuccin-macchiato",
    "catppuccin-frappe",
    "catppuccin-latte",
    "dracula",
    "tokyo-night",
    "tokyo-night-storm",
    "tokyo-night-day",
    "solarized-dark",
    "solarized-light",
    "everforest-dark",
    "everforest-light",
    "rose-pine",
    "rose-pine-moon",
    "rose-pine-dawn",
    "kanagawa",
    "monokai",
    "github-dark",
    "github-light",
    "ayu-dark",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserConfig {
    /// Theme ID: `"system"` or a built-in mnemoloom theme name.
    pub theme: String,
    /// Show reasoning / thought blocks in the chat view.
    pub show_thoughts: bool,
    /// Show tool call blocks in the chat view.
    pub show_tools: bool,
    /// Collapse consecutive tool calls into one expandable summary line.
    pub group_tools: bool,
    /// Stable "agent:session_id" keys, never process-local run IDs.
    pub pinned_sessions: BTreeSet<String>,
}

impl Default for UserConfig {
    fn default() -> Self {
        Self {
            theme: "system".to_string(),
            show_thoughts: true,
            show_tools: true,
            group_tools: true,
            pinned_sessions: BTreeSet::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ConfigPatch {
    pub theme: Option<String>,
    pub show_thoughts: Option<bool>,
    pub show_tools: Option<bool>,
    pub group_tools: Option<bool>,
    pub pin: Option<PinChange>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PinChange {
    key: String,
    pinned: bool,
}

pub fn is_valid_theme(name: &str) -> bool {
    VALID_THEMES.contains(&name)
}

pub struct ConfigStore {
    path: PathBuf,
    value: Mutex<UserConfig>,
}

impl ConfigStore {
    /// Load user config from `path`, falling back to defaults when missing.
    pub fn open(path: PathBuf) -> anyhow::Result<Self> {
        let mut config = match fs::read_to_string(&path) {
            Ok(text) if text.trim().is_empty() => UserConfig::default(),
            Ok(text) => serde_json::from_str::<UserConfig>(&text)
                .with_context(|| format!("parse config {}", path.display()))?,
            Err(e) if e.kind() == ErrorKind::NotFound => UserConfig::default(),
            Err(e) => return Err(e).with_context(|| format!("read config {}", path.display())),
        };
        if !is_valid_theme(&config.theme) {
            config.theme = UserConfig::default().theme;
        }
        Ok(Self {
            path,
            value: Mutex::new(config),
        })
    }

    pub fn get(&self) -> UserConfig {
        self.value.lock().unwrap().clone()
    }

    pub fn update(&self, patch: ConfigPatch) -> Result<UserConfig, String> {
        let mut guard = self.value.lock().unwrap();
        let mut next = guard.clone();
        if let Some(theme) = patch.theme {
            let trimmed = theme.trim();
            if !is_valid_theme(trimmed) {
                return Err(format!("Unknown theme `{trimmed}`."));
            }
            next.theme = trimmed.to_string();
        }
        if let Some(show_thoughts) = patch.show_thoughts {
            next.show_thoughts = show_thoughts;
        }
        if let Some(show_tools) = patch.show_tools {
            next.show_tools = show_tools;
        }
        if let Some(group_tools) = patch.group_tools {
            next.group_tools = group_tools;
        }
        if let Some(pin) = patch.pin {
            if pin.pinned {
                next.pinned_sessions.insert(pin.key);
            } else {
                next.pinned_sessions.remove(&pin.key);
            }
        }
        write_atomic(&self.path, &next).map_err(|e| format!("Cannot save config: {e}"))?;
        *guard = next.clone();
        Ok(next)
    }
}

fn write_atomic(path: &Path, config: &UserConfig) -> anyhow::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(config)?;
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    fs::write(&tmp, format!("{json}\n"))?;
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_config(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("switchboard-cfg-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("config.json")
    }

    #[test]
    fn missing_file_uses_defaults() {
        let path = temp_config("missing");
        let store = ConfigStore::open(path).unwrap();
        assert_eq!(store.get(), UserConfig::default());
    }

    #[test]
    fn update_persists_and_merges_partially() {
        let path = temp_config("persist");
        let store = ConfigStore::open(path.clone()).unwrap();
        let updated = store
            .update(ConfigPatch {
                theme: Some("github-dark".into()),
                show_thoughts: Some(false),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(updated.theme, "github-dark");
        assert!(!updated.show_thoughts);
        assert!(updated.show_tools);
        assert!(updated.group_tools);

        let updated = store
            .update(ConfigPatch {
                show_tools: Some(false),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(updated.theme, "github-dark");
        assert!(!updated.show_thoughts);
        assert!(!updated.show_tools);

        let reloaded = ConfigStore::open(path.clone()).unwrap();
        assert_eq!(reloaded.get(), updated);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn pin_changes_preserve_other_sessions_and_survive_reload() {
        let path = temp_config("pins");
        let store = ConfigStore::open(path.clone()).unwrap();
        for (key, pinned) in [("codex:1", true), ("agy:1", true), ("codex:1", false)] {
            store
                .update(ConfigPatch {
                    pin: Some(PinChange {
                        key: key.into(),
                        pinned,
                    }),
                    ..Default::default()
                })
                .unwrap();
        }
        let reloaded = ConfigStore::open(path.clone()).unwrap();
        assert_eq!(
            reloaded.get().pinned_sessions,
            BTreeSet::from(["agy:1".into()])
        );
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn rejects_unknown_theme() {
        let path = temp_config("invalid-theme");
        let store = ConfigStore::open(path.clone()).unwrap();
        let err = store
            .update(ConfigPatch {
                theme: Some("not-a-theme".into()),
                ..Default::default()
            })
            .unwrap_err();
        assert!(err.contains("Unknown theme"), "{err}");
        assert_eq!(store.get().theme, "system");
    }

    #[test]
    fn fills_missing_fields_with_defaults() {
        let path = temp_config("partial-file");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"theme":"nord"}"#).unwrap();
        let store = ConfigStore::open(path.clone()).unwrap();
        assert_eq!(
            store.get(),
            UserConfig {
                theme: "nord".into(),
                show_thoughts: true,
                show_tools: true,
                group_tools: true,
                pinned_sessions: BTreeSet::new(),
            }
        );
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
