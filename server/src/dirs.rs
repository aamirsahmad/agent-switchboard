//! Filesystem directory completion and tilde expansion for new sessions.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

const MAX_ENTRIES: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DirMatchKind {
    Child,
    Prefix,
    Substring,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DirEntry {
    pub path: String,
    pub name: String,
    pub kind: DirMatchKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DirSuggestions {
    pub query: String,
    pub exists: bool,
    pub base: String,
    pub completion: Option<String>,
    pub entries: Vec<DirEntry>,
}

/// Expand a leading `~` or `~/...` against `home`.
pub fn expand_tilde(input: &str, home: &Path) -> PathBuf {
    if input == "~" {
        return home.to_path_buf();
    }
    if let Some(rest) = input.strip_prefix("~/") {
        return home.join(rest);
    }
    PathBuf::from(input)
}

/// Resolve and clean a user-provided working directory for starting a run.
pub fn normalize_cwd(input: &str, home: &Path) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return home.to_string_lossy().into_owned();
    }
    let expanded = expand_tilde(trimmed, home);
    let text = expanded.to_string_lossy();
    if text.len() > 1 {
        text.trim_end_matches('/').to_string()
    } else {
        text.into_owned()
    }
}

fn format_display(path: &Path, home: &Path, use_tilde: bool) -> String {
    if use_tilde {
        if path == home {
            return "~".to_string();
        }
        if let Ok(rel) = path.strip_prefix(home) {
            let rel_str = rel.to_string_lossy();
            if rel_str.is_empty() {
                return "~".to_string();
            }
            return format!("~/{rel_str}");
        }
    }
    let text = path.to_string_lossy();
    if text.len() > 1 {
        text.trim_end_matches('/').to_string()
    } else {
        text.into_owned()
    }
}

fn join_display(base: &str, child: &str) -> String {
    if base == "/" {
        format!("/{child}")
    } else {
        format!("{base}/{child}")
    }
}

fn list_subdirs(dir: &Path, show_hidden: bool) -> Vec<(String, PathBuf)> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            out.push((name, path));
        }
    }
    out
}

/// Case-insensitive longest common prefix, preserving casing from the first string.
fn longest_common_prefix(items: &[&str]) -> String {
    let Some(first) = items.first() else {
        return String::new();
    };
    let first_chars: Vec<char> = first.chars().collect();
    let mut prefix_len = first_chars.len();
    for item in &items[1..] {
        let mut matched = 0;
        for (a, b) in first_chars.iter().take(prefix_len).zip(item.chars()) {
            if a.to_lowercase().eq(b.to_lowercase()) {
                matched += 1;
            } else {
                break;
            }
        }
        prefix_len = matched;
        if prefix_len == 0 {
            break;
        }
    }
    first_chars.into_iter().take(prefix_len).collect()
}

/// Suggest directories matching `query` for interactive path completion.
pub fn suggest(query: &str, home: &Path) -> DirSuggestions {
    let trimmed = query.trim();
    let use_tilde = trimmed.is_empty()
        || trimmed == "~"
        || trimmed.starts_with("~/")
        || !trimmed.starts_with('/');

    let resolved = if trimmed.is_empty() || trimmed == "~" || trimmed == "~/" {
        home.to_path_buf()
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        home.join(rest)
    } else if trimmed.starts_with('/') {
        PathBuf::from(trimmed)
    } else {
        home.join(trimmed)
    };

    let exists = resolved.is_dir();
    let trailing_slash = trimmed.ends_with('/');
    let trailing_dot = trimmed == "." || trimmed.ends_with("/.");

    // When the user typed an existing directory (with or without `/`), list its
    // subdirectories right away so typing `~/dev` immediately reveals dirs inside `~/dev`.
    if !trailing_dot && (trimmed.is_empty() || trimmed == "~" || trailing_slash || exists) {
        let base = format_display(&resolved, home, use_tilde);
        let mut children = list_subdirs(&resolved, false);
        children.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()).then(a.0.cmp(&b.0)));

        let mut entries: Vec<DirEntry> = children
            .into_iter()
            .take(MAX_ENTRIES)
            .map(|(name, path)| DirEntry {
                path: format_display(&path, home, use_tilde),
                name,
                kind: DirMatchKind::Child,
            })
            .collect();

        // If the user typed `~/dev` without a trailing slash, also include any
        // other sibling directories sharing that prefix (e.g. `~/dev-tools`).
        if exists
            && !trailing_slash
            && !trimmed.is_empty()
            && trimmed != "~"
            && let (Some(parent), Some(base_name)) =
                (resolved.parent(), resolved.file_name().and_then(|n| n.to_str()))
        {
            let needle_lower = base_name.to_lowercase();
            let show_hidden = base_name.starts_with('.');
            let mut siblings: Vec<(String, PathBuf)> = list_subdirs(parent, show_hidden)
                .into_iter()
                .filter(|(name, _)| {
                    name != base_name && name.to_lowercase().starts_with(&needle_lower)
                })
                .collect();
            siblings.sort_by(|a, b| {
                a.0.to_lowercase().cmp(&b.0.to_lowercase()).then(a.0.cmp(&b.0))
            });
            for (name, path) in siblings {
                if entries.len() >= MAX_ENTRIES {
                    break;
                }
                entries.push(DirEntry {
                    path: format_display(&path, home, use_tilde),
                    name,
                    kind: DirMatchKind::Prefix,
                });
            }
        }

        let has_children = entries.iter().any(|e| e.kind == DirMatchKind::Child);
        let completion = if trimmed == "~" {
            Some("~/".to_string())
        } else if exists && !trailing_slash && !trimmed.is_empty() {
            if base == "/" || !has_children {
                None
            } else {
                Some(format!("{base}/"))
            }
        } else if trailing_slash {
            let child_names: Vec<&str> = entries
                .iter()
                .filter(|e| e.kind == DirMatchKind::Child)
                .map(|e| e.name.as_str())
                .collect();
            if child_names.len() == 1 {
                Some(format!("{}/", entries[0].path))
            } else if child_names.len() > 1 {
                let lcp = longest_common_prefix(&child_names);
                if !lcp.is_empty() {
                    Some(join_display(&base, &lcp))
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        return DirSuggestions {
            query: trimmed.to_string(),
            exists,
            base,
            completion,
            entries,
        };
    }

    // Partial directory segment (e.g. `~/dev/ag` or `/usr/lo` or `de`).
    let (parent_path, needle) = match trimmed.rsplit_once('/') {
        Some((parent_str, needle)) => {
            let parent = if parent_str.is_empty() {
                PathBuf::from("/")
            } else if parent_str == "~" {
                home.to_path_buf()
            } else if let Some(rest) = parent_str.strip_prefix("~/") {
                home.join(rest)
            } else if parent_str.starts_with('/') {
                PathBuf::from(parent_str)
            } else {
                home.join(parent_str)
            };
            (parent, needle)
        }
        None => (home.to_path_buf(), trimmed),
    };

    let base = format_display(&parent_path, home, use_tilde);
    let show_hidden = needle.starts_with('.');
    let needle_lower = needle.to_lowercase();

    let mut matched: Vec<(u8, String, PathBuf, DirMatchKind)> = list_subdirs(&parent_path, show_hidden)
        .into_iter()
        .filter_map(|(name, path)| {
            let lower = name.to_lowercase();
            if name.starts_with(needle) {
                Some((0, name, path, DirMatchKind::Prefix))
            } else if lower.starts_with(&needle_lower) {
                Some((1, name, path, DirMatchKind::Prefix))
            } else if lower.contains(&needle_lower) {
                Some((2, name, path, DirMatchKind::Substring))
            } else {
                None
            }
        })
        .collect();

    matched.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
            .then_with(|| a.1.cmp(&b.1))
    });

    let entries: Vec<DirEntry> = matched
        .into_iter()
        .take(MAX_ENTRIES)
        .map(|(_, name, path, kind)| DirEntry {
            path: format_display(&path, home, use_tilde),
            name,
            kind,
        })
        .collect();

    let prefix_entries: Vec<&DirEntry> = entries
        .iter()
        .filter(|e| e.kind == DirMatchKind::Prefix)
        .collect();

    let completion = if prefix_entries.len() == 1 {
        Some(format!("{}/", prefix_entries[0].path))
    } else if prefix_entries.len() > 1 {
        let names: Vec<&str> = prefix_entries.iter().map(|e| e.name.as_str()).collect();
        let lcp = longest_common_prefix(&names);
        if lcp.len() > needle.len() || (lcp.len() == needle.len() && lcp != needle) {
            Some(join_display(&base, &lcp))
        } else {
            None
        }
    } else if entries.len() == 1 {
        Some(format!("{}/", entries[0].path))
    } else {
        None
    };

    DirSuggestions {
        query: trimmed.to_string(),
        exists: false,
        base,
        completion,
        entries,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_tree(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("switchboard-dirs-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("dev/agent-switchboard")).unwrap();
        fs::create_dir_all(root.join("dev/agent-tools")).unwrap();
        fs::create_dir_all(root.join("dev/mnemoloom")).unwrap();
        fs::create_dir_all(root.join("dev/.hidden-repo")).unwrap();
        fs::create_dir_all(root.join("dev-archive")).unwrap();
        fs::create_dir_all(root.join("Desktop")).unwrap();
        fs::create_dir_all(root.join(".config/agent-switchboard")).unwrap();
        fs::write(root.join("dev/README.md"), "not a dir").unwrap();
        root
    }

    #[test]
    fn expand_and_normalize_handles_tilde_and_trailing_slash() {
        let home = PathBuf::from("/Users/alice");
        assert_eq!(normalize_cwd("", &home), "/Users/alice");
        assert_eq!(normalize_cwd("~", &home), "/Users/alice");
        assert_eq!(normalize_cwd("~/", &home), "/Users/alice");
        assert_eq!(normalize_cwd("~/dev/app/", &home), "/Users/alice/dev/app");
        assert_eq!(normalize_cwd("/", &home), "/");
    }

    #[test]
    fn typing_existing_dir_without_slash_shows_children_and_siblings() {
        let home = make_tree("existing");
        let res = suggest("~/dev", &home);
        assert!(res.exists);
        assert_eq!(res.completion.as_deref(), Some("~/dev/"));
        let paths: Vec<&str> = res.entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(
            paths,
            vec![
                "~/dev/agent-switchboard",
                "~/dev/agent-tools",
                "~/dev/mnemoloom",
                "~/dev-archive"
            ]
        );
        assert_eq!(res.entries[0].kind, DirMatchKind::Child);
        assert_eq!(res.entries[3].kind, DirMatchKind::Prefix);
    }

    #[test]
    fn partial_prefix_computes_lcp_and_unique_completion() {
        let home = make_tree("prefix");
        let multi = suggest("~/dev/ag", &home);
        assert!(!multi.exists);
        assert_eq!(multi.completion.as_deref(), Some("~/dev/agent-"));
        assert_eq!(multi.entries.len(), 2);

        let unique = suggest("~/dev/agent-s", &home);
        assert_eq!(unique.completion.as_deref(), Some("~/dev/agent-switchboard/"));
        assert_eq!(unique.entries.len(), 1);
    }

    #[test]
    fn substring_fallback_matches_and_completes_when_unique() {
        let home = make_tree("substring");
        let res = suggest("~/dev/switch", &home);
        assert_eq!(res.entries.len(), 1);
        assert_eq!(res.entries[0].path, "~/dev/agent-switchboard");
        assert_eq!(res.entries[0].kind, DirMatchKind::Substring);
        assert_eq!(res.completion.as_deref(), Some("~/dev/agent-switchboard/"));
    }

    #[test]
    fn dotfiles_hidden_until_dot_is_typed() {
        let home = make_tree("dotfiles");
        let normal = suggest("~/dev/", &home);
        assert!(normal.entries.iter().all(|e| !e.name.starts_with('.')));

        let hidden = suggest("~/dev/.", &home);
        assert_eq!(hidden.entries.len(), 1);
        assert_eq!(hidden.entries[0].path, "~/dev/.hidden-repo");
        assert_eq!(hidden.completion.as_deref(), Some("~/dev/.hidden-repo/"));
    }

    #[test]
    fn absolute_paths_preserve_absolute_format() {
        let home = make_tree("abs");
        let query = format!("{}/dev/mn", home.display());
        let res = suggest(&query, &home);
        let expected = format!("{}/dev/mnemoloom", home.display());
        assert_eq!(res.entries.len(), 1);
        assert_eq!(res.entries[0].path, expected);
        assert_eq!(res.completion.as_deref(), Some(format!("{expected}/").as_str()));
    }
}
