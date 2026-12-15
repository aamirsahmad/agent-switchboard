//! User preferences persisted on the server as JSON.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::runs::{Mode, is_known_effort, validate_model};

const MAX_PRESET_NAME: usize = 64;
const MAX_PRESETS_PER_PROJECT: usize = 50;
const MAX_PRESET_PROJECTS: usize = 500;
const MAX_PROJECT_KEY: usize = 4096;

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

/// Valid terminal preferences: `"auto"` or a supported macOS terminal app ID.
pub const VALID_TERMINALS: &[&str] = &["auto", "terminal", "iterm", "ghostty", "wezterm"];

/// Valid editor deep-link IDs for the command palette.
pub const VALID_EDITORS: &[&str] = &["vscode", "cursor", "zed"];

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
    /// Suggested model IDs per agent. Edit the file to change them.
    pub models: Models,
    /// Worktree paths that Switchboard created. The server never removes them.
    pub worktrees: BTreeSet<String>,
    /// Named composer presets keyed by project identity (`git:<common_dir>` or `cwd:<root>`).
    pub presets: BTreeMap<String, Vec<Preset>>,
    /// Preferred terminal app for native desktop launch (`"auto"` or app ID).
    pub terminal: String,
    /// Enabled editor deep-link IDs shown in the command palette.
    pub editors: Vec<String>,
    /// Show editor deep links on non-localhost desktop browsers.
    pub remote_editor_links: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Models {
    pub claude: Vec<String>,
    pub codex: Vec<String>,
    pub agy: Vec<String>,
}

impl Default for Models {
    fn default() -> Self {
        let list = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect();
        Self {
            claude: list(&["opus", "sonnet", "haiku"]),
            codex: list(&["gpt-5.5", "gpt-5.4", "gpt-5.4-mini"]),
            agy: list(&["gemini-4-neon-high", "gemini-4-carbon-high"]),
        }
    }
}

impl Default for UserConfig {
    fn default() -> Self {
        Self {
            theme: "system".to_string(),
            show_thoughts: true,
            show_tools: true,
            group_tools: true,
            pinned_sessions: BTreeSet::new(),
            models: Models::default(),
            worktrees: BTreeSet::new(),
            presets: BTreeMap::new(),
            terminal: "auto".to_string(),
            editors: VALID_EDITORS.iter().map(|s| s.to_string()).collect(),
            remote_editor_links: false,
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
    pub preset: Option<PresetChange>,
    pub terminal: Option<String>,
    pub editors: Option<Vec<String>>,
    pub remote_editor_links: Option<bool>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PinChange {
    key: String,
    pinned: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum PresetChange {
    Save { project: String, preset: Preset },
    Delete { project: String, name: String },
}

pub fn is_valid_theme(name: &str) -> bool {
    VALID_THEMES.contains(&name)
}

fn validate_project_key(project: &str) -> Result<String, String> {
    let trimmed = project.trim();
    let rest = trimmed
        .strip_prefix("git:")
        .or_else(|| trimmed.strip_prefix("cwd:"))
        .unwrap_or("");
    if rest.is_empty() || trimmed.len() > MAX_PROJECT_KEY || trimmed.chars().any(char::is_control) {
        return Err("Invalid project identity.".to_string());
    }
    Ok(trimmed.to_string())
}

fn validate_preset(mut preset: Preset) -> Result<Preset, String> {
    preset.name = preset.name.trim().to_string();
    if preset.name.is_empty()
        || preset.name.chars().count() > MAX_PRESET_NAME
        || preset.name.chars().any(char::is_control)
    {
        return Err(format!(
            "Preset name must be 1 to {MAX_PRESET_NAME} characters."
        ));
    }
    preset.model = preset
        .model
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty());
    if let Some(model) = &preset.model {
        validate_model(model)?;
    }
    preset.effort = preset
        .effort
        .map(|e| e.trim().to_string())
        .filter(|e| !e.is_empty());
    if let Some(effort) = &preset.effort
        && !is_known_effort(effort)
    {
        return Err(format!("The reasoning effort `{effort}` is not valid."));
    }
    if preset.model.is_none() && preset.effort.is_none() && preset.mode.is_none() {
        return Err("A preset must include at least one of model, effort, or mode.".to_string());
    }
    Ok(preset)
}

pub fn is_valid_terminal(name: &str) -> bool {
    VALID_TERMINALS.contains(&name)
}

pub fn is_valid_editor(name: &str) -> bool {
    VALID_EDITORS.contains(&name)
}

fn dedup_valid_editors(list: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for item in list {
        if is_valid_editor(&item) && !out.contains(&item) {
            out.push(item);
        }
    }
    out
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
        if !is_valid_terminal(&config.terminal) {
            config.terminal = UserConfig::default().terminal;
        }
        config.editors = dedup_valid_editors(config.editors);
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
        if let Some(change) = patch.preset {
            match change {
                PresetChange::Save { project, preset } => {
                    let key = validate_project_key(&project)?;
                    let preset = validate_preset(preset)?;
                    if !next.presets.contains_key(&key)
                        && next.presets.len() >= MAX_PRESET_PROJECTS
                    {
                        return Err("Too many projects with saved presets.".to_string());
                    }
                    let list = next.presets.entry(key).or_default();
                    if let Some(existing) = list
                        .iter_mut()
                        .find(|p| p.name.eq_ignore_ascii_case(&preset.name))
                    {
                        *existing = preset;
                    } else {
                        if list.len() >= MAX_PRESETS_PER_PROJECT {
                            return Err("This project already has the maximum number of presets.".to_string());
                        }
                        list.push(preset);
                    }
                }
                PresetChange::Delete { project, name } => {
                    let key = validate_project_key(&project)?;
                    let target = name.trim();
                    if let Some(list) = next.presets.get_mut(&key) {
                        list.retain(|p| !p.name.eq_ignore_ascii_case(target));
                        if list.is_empty() {
                            next.presets.remove(&key);
                        }
                    }
                }
            }
        }
        if let Some(terminal) = patch.terminal {
            let trimmed = terminal.trim();
            if !is_valid_terminal(trimmed) {
                return Err(format!("Unknown terminal `{trimmed}`."));
            }
            next.terminal = trimmed.to_string();
        }
        if let Some(editors) = patch.editors {
            let mut cleaned = Vec::new();
            for editor in editors {
                let trimmed = editor.trim();
                if !is_valid_editor(trimmed) {
                    return Err(format!("Unknown editor `{trimmed}`."));
                }
                if !cleaned.iter().any(|existing| existing == trimmed) {
                    cleaned.push(trimmed.to_string());
                }
            }
            next.editors = cleaned;
        }
        if let Some(remote_editor_links) = patch.remote_editor_links {
            next.remote_editor_links = remote_editor_links;
        }
        write_atomic(&self.path, &next).map_err(|e| format!("Cannot save config: {e}"))?;
        *guard = next.clone();
        Ok(next)
    }

    /// Record a worktree that Switchboard created, so that the UI can label it.
    pub fn add_worktree(&self, path: &str) -> Result<(), String> {
        let mut guard = self.value.lock().unwrap();
        let mut next = guard.clone();
        next.worktrees.insert(path.to_string());
        write_atomic(&self.path, &next).map_err(|e| format!("Cannot save config: {e}"))?;
        *guard = next;
        Ok(())
    }
}

/// Write JSON to a temporary file and rename it, so a crash never leaves half a file.
pub fn write_atomic(path: &Path, value: &impl Serialize) -> anyhow::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(value)?;
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    fs::write(&tmp, format!("{json}\n"))?;
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_config(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("switchboard-cfg-{name}-{}", std::process::id()));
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
    fn worktrees_survive_reload() {
        let path = temp_config("worktrees");
        let store = ConfigStore::open(path.clone()).unwrap();
        store.add_worktree("/tmp/app-worktrees/x").unwrap();
        let reloaded = ConfigStore::open(path.clone()).unwrap();
        assert_eq!(
            reloaded.get().worktrees,
            BTreeSet::from(["/tmp/app-worktrees/x".into()])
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
                ..UserConfig::default()
            }
        );
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn project_presets_save_update_delete_and_persist() {
        let path = temp_config("presets");
        let store = ConfigStore::open(path.clone()).unwrap();
        let project = "git:/repo/.git".to_string();
        store
            .update(ConfigPatch {
                preset: Some(PresetChange::Save {
                    project: project.clone(),
                    preset: Preset {
                        name: " Quick fix ".into(),
                        model: Some(" gpt-5.4-mini ".into()),
                        effort: Some("low".into()),
                        mode: Some(Mode::Edit),
                    },
                }),
                ..Default::default()
            })
            .unwrap();
        store
            .update(ConfigPatch {
                preset: Some(PresetChange::Save {
                    project: project.clone(),
                    preset: Preset {
                        name: "Deep review".into(),
                        model: Some("opus".into()),
                        effort: Some("high".into()),
                        mode: Some(Mode::Read),
                    },
                }),
                ..Default::default()
            })
            .unwrap();
        // Updating by name (case-insensitive) replaces in place.
        store
            .update(ConfigPatch {
                preset: Some(PresetChange::Save {
                    project: project.clone(),
                    preset: Preset {
                        name: "quick fix".into(),
                        model: None,
                        effort: Some("medium".into()),
                        mode: Some(Mode::Edit),
                    },
                }),
                ..Default::default()
            })
            .unwrap();

        let reloaded = ConfigStore::open(path.clone()).unwrap();
        let saved = &reloaded.get().presets[&project];
        assert_eq!(saved.len(), 2);
        assert_eq!(
            saved[0],
            Preset {
                name: "quick fix".into(),
                model: None,
                effort: Some("medium".into()),
                mode: Some(Mode::Edit),
            }
        );
        assert_eq!(saved[1].name, "Deep review");

        for name in ["quick fix", "Deep review"] {
            store
                .update(ConfigPatch {
                    preset: Some(PresetChange::Delete {
                        project: project.clone(),
                        name: name.into(),
                    }),
                    ..Default::default()
                })
                .unwrap();
        }
        assert!(!store.get().presets.contains_key(&project));
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn rejects_invalid_presets() {
        let path = temp_config("invalid-presets");
        let store = ConfigStore::open(path.clone()).unwrap();
        let save = |project: &str, preset: Preset| {
            store.update(ConfigPatch {
                preset: Some(PresetChange::Save {
                    project: project.into(),
                    preset,
                }),
                ..Default::default()
            })
        };
        assert!(save("bad-key", Preset { name: "x".into(), model: None, effort: None, mode: Some(Mode::Read) }).is_err());
        assert!(save("git:", Preset { name: "x".into(), model: None, effort: None, mode: Some(Mode::Read) }).is_err());
        assert!(save("cwd:/tmp", Preset { name: "   ".into(), model: None, effort: None, mode: Some(Mode::Read) }).is_err());
        assert!(save("cwd:/tmp", Preset { name: "x".into(), model: Some("bad model".into()), effort: None, mode: Some(Mode::Read) }).is_err());
        assert!(save("cwd:/tmp", Preset { name: "x".into(), model: None, effort: Some("turbo".into()), mode: Some(Mode::Read) }).is_err());
        assert!(save("cwd:/tmp", Preset { name: "x".into(), model: None, effort: None, mode: None }).is_err());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn validates_and_persists_terminal_and_editor_settings() {
        let path = temp_config("open-in");
        let store = ConfigStore::open(path.clone()).unwrap();
        let updated = store
            .update(ConfigPatch {
                terminal: Some("iterm".into()),
                editors: Some(vec!["zed".into(), "vscode".into(), "zed".into()]),
                remote_editor_links: Some(true),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(updated.terminal, "iterm");
        assert_eq!(updated.editors, vec!["zed", "vscode"]);
        assert!(updated.remote_editor_links);

        let err = store
            .update(ConfigPatch {
                terminal: Some("unknown-term".into()),
                ..Default::default()
            })
            .unwrap_err();
        assert!(err.contains("Unknown terminal"), "{err}");

        let err = store
            .update(ConfigPatch {
                editors: Some(vec!["vscode".into(), "vim".into()]),
                ..Default::default()
            })
            .unwrap_err();
        assert!(err.contains("Unknown editor"), "{err}");

        let reloaded = ConfigStore::open(path.clone()).unwrap();
        assert_eq!(reloaded.get(), updated);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn open_sanitizes_invalid_terminal_and_editors_from_disk() {
        let path = temp_config("sanitize-open-in");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            r#"{"terminal":"bogus","editors":["cursor","bogus","cursor"]}"#,
        )
        .unwrap();
        let store = ConfigStore::open(path.clone()).unwrap();
        assert_eq!(store.get().terminal, "auto");
        assert_eq!(store.get().editors, vec!["cursor"]);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
