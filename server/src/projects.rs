//! Read-only repository metadata, cached independently of transcript changes.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Project {
    /// Primary repository directory, or the cwd for a non-git session.
    pub root: String,
    pub name: String,
    /// Absent for detached HEADs and non-git directories.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// Absolute checkout root, not the session's possibly nested cwd.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    /// Canonical common git directory: the identity shared by linked worktrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_common_dir: Option<String>,
}

const TTL: Duration = Duration::from_secs(30);
const CAPACITY: usize = 2_048;
const PROBE_TIMEOUT: Duration = Duration::from_millis(500);

struct Cached {
    checked: Instant,
    project: Project,
}

#[derive(Default)]
pub struct Projects {
    directories: Mutex<HashMap<PathBuf, Cached>>,
}

impl Projects {
    pub fn get(&self, cwd: &str, deadline: Instant) -> Option<Project> {
        self.get_at(cwd, Instant::now(), deadline)
    }

    fn get_at(&self, cwd: &str, now: Instant, deadline: Instant) -> Option<Project> {
        if cwd.trim().is_empty() {
            return None;
        }
        let directory = PathBuf::from(cwd);
        // Keep the lock through inspection to coalesce simultaneous API/indexer misses.
        let mut cache = self.directories.lock().unwrap();
        let cached = cache.get(&directory);
        if Instant::now() >= deadline
            || cached.is_some_and(|entry| now.saturating_duration_since(entry.checked) < TTL)
        {
            return cached.map(|entry| entry.project.clone());
        }
        let probe_deadline = Instant::now() + PROBE_TIMEOUT;
        let project = inspect(&directory, deadline.min(probe_deadline));
        // The final probe of a cold list may have had only milliseconds left.
        // Retry it next poll instead of caching an incomplete result for the TTL.
        if deadline < probe_deadline && Instant::now() >= deadline {
            return cached.map(|entry| entry.project.clone());
        }
        if cache.len() >= CAPACITY
            && !cache.contains_key(&directory)
            && let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, entry)| entry.checked)
                .map(|(path, _)| path.clone())
        {
            cache.remove(&oldest);
        }
        cache.insert(
            directory,
            Cached {
                checked: now,
                project: project.clone(),
            },
        );
        Some(project)
    }
}

fn inspect(directory: &Path, deadline: Instant) -> Project {
    // Never resolve a relative session cwd against the server's own repository.
    let canonical = if directory.is_absolute() {
        fs::canonicalize(directory).unwrap_or_else(|_| directory.to_path_buf())
    } else {
        directory.to_path_buf()
    };
    let fallback = || Project {
        root: canonical.to_string_lossy().into_owned(),
        name: name(&canonical),
        branch: None,
        worktree: None,
        git_common_dir: None,
    };
    if !directory.is_absolute() || !canonical.is_dir() {
        return fallback();
    }
    // One process for a normal checkout. rev-parse writes the earlier answers
    // even when --show-toplevel (bare) or HEAD (unborn) subsequently fails.
    let Some(output) = git(
        &canonical,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
            "--is-inside-work-tree",
            "--show-toplevel",
            "--symbolic-full-name",
            "HEAD",
        ],
        deadline,
    ) else {
        return fallback();
    };
    let Ok(text) = String::from_utf8(output.stdout) else {
        return fallback();
    };
    let mut lines = text.lines();
    let Some(common) = lines
        .next()
        .filter(|path| Path::new(path).is_absolute())
        .and_then(|path| fs::canonicalize(path).ok())
    else {
        return fallback();
    };
    let worktree = match lines.next() {
        Some("true") => {
            let Some(path) = lines.next().filter(|path| Path::new(path).is_absolute()) else {
                return fallback();
            };
            Some(path.to_owned())
        }
        Some("false") => None,
        _ => return fallback(),
    };
    let head = lines.next();
    if lines.next().is_some() {
        return fallback();
    }
    let reference = if output.status.success() {
        head.map(str::to_owned)
    } else {
        git(&canonical, &["symbolic-ref", "--quiet", "HEAD"], deadline)
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok())
    };
    let branch = reference
        .as_deref()
        .and_then(|reference| reference.trim_end().strip_prefix("refs/heads/"))
        .map(str::to_owned);
    let root = if common.file_name().is_some_and(|name| name == ".git") {
        common.parent().unwrap_or(&common)
    } else {
        // Bare repositories and separate git directories are their own identity.
        &common
    };
    Project {
        root: root.to_string_lossy().into_owned(),
        name: name(root),
        branch,
        worktree,
        git_common_dir: Some(common.to_string_lossy().into_owned()),
    }
}

fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn git(directory: &Path, args: &[&str], deadline: Instant) -> Option<Output> {
    let mut command = Command::new("git");
    command
        .current_dir(directory)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_NAMESPACE")
        .env_remove("GIT_CEILING_DIRECTORIES")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1");
    bounded_output(&mut command, deadline)
}

fn bounded_output(command: &mut Command, deadline: Instant) -> Option<Output> {
    if Instant::now() >= deadline {
        return None;
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return child.wait_with_output().ok(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(2)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "switchboard-projects-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(fs::canonicalize(path).unwrap())
        }

        fn init(&self, path: &str) -> PathBuf {
            let path = self.0.join(path);
            fs::create_dir_all(&path).unwrap();
            run(&path, &["init", "-b", "main"]);
            path
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn run(directory: &Path, args: &[&str]) {
        let output = Command::new("git")
            .current_dir(directory)
            .args([
                "-c",
                "user.name=Switchboard test",
                "-c",
                "user.email=switchboard@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_COMMON_DIR")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn get(projects: &Projects, path: &Path) -> Project {
        projects
            .get(path.to_str().unwrap(), Instant::now() + PROBE_TIMEOUT)
            .unwrap()
    }

    #[test]
    fn stops_slow_commands_and_skips_cache_misses_after_budget() {
        let mut sleep = Command::new("sleep");
        sleep.arg("5");
        let start = Instant::now();
        assert!(bounded_output(&mut sleep, start + Duration::from_millis(30)).is_none());
        assert!(start.elapsed() < Duration::from_secs(2));

        let projects = Projects::default();
        let temp = Temp::new();
        let project = get(&projects, &temp.0);
        assert_eq!(projects.get(temp.0.to_str().unwrap(), start), Some(project));
        assert_eq!(projects.get("/uncached", start), None);
        assert_eq!(projects.directories.lock().unwrap().len(), 1);
    }

    #[test]
    fn worktrees_share_identity_but_keep_checkout_and_branch() {
        let temp = Temp::new();
        let root = temp.init("app with spaces; $(not-a-command)");
        run(&root, &["commit", "--allow-empty", "-m", "Initial"]);
        let linked = temp.0.join("feature checkout");
        run(
            &root,
            &[
                "worktree",
                "add",
                "-b",
                "feature/test",
                linked.to_str().unwrap(),
            ],
        );
        let nested = linked.join("src/deep");
        fs::create_dir_all(&nested).unwrap();
        let projects = Projects::default();
        let main = get(&projects, &root);
        let feature = get(&projects, &nested);
        assert_eq!(main.git_common_dir, feature.git_common_dir);
        assert_eq!(main.root, feature.root);
        assert_eq!(main.root, root.to_str().unwrap());
        assert_eq!(main.name, "app with spaces; $(not-a-command)");
        assert_eq!(main.branch.as_deref(), Some("main"));
        assert_eq!(feature.branch.as_deref(), Some("feature/test"));
        assert_eq!(feature.worktree.as_deref(), linked.to_str());
        assert_eq!(main.worktree.as_deref(), root.to_str());
    }

    #[test]
    fn same_named_repositories_stay_distinct_and_nested_cwds_group() {
        let temp = Temp::new();
        let first = temp.init("one/app");
        let second = temp.init("two/app");
        fs::create_dir_all(first.join("src")).unwrap();
        let projects = Projects::default();
        let a = get(&projects, &first);
        let b = get(&projects, &second);
        assert_eq!(a, get(&projects, &first.join("src")));
        assert_eq!(a.name, b.name);
        assert_ne!(a.git_common_dir, b.git_common_dir);
    }

    #[test]
    fn handles_unborn_and_detached_heads() {
        let temp = Temp::new();
        let root = temp.init("app");
        assert_eq!(
            get(&Projects::default(), &root).branch.as_deref(),
            Some("main")
        );
        run(&root, &["commit", "--allow-empty", "-m", "Initial"]);
        run(&root, &["checkout", "--detach"]);
        let project = get(&Projects::default(), &root);
        assert!(project.branch.is_none());
        assert!(project.git_common_dir.is_some());
        assert_eq!(project.worktree.as_deref(), root.to_str());
        let json = serde_json::to_value(project).unwrap();
        assert!(json.get("branch").is_none());
    }

    #[test]
    fn supports_bare_repositories() {
        let temp = Temp::new();
        let bare = temp.0.join("bare.git");
        fs::create_dir_all(&bare).unwrap();
        run(&bare, &["init", "--bare", "-b", "main"]);
        let project = get(&Projects::default(), &bare);
        assert_eq!(project.root, bare.to_str().unwrap());
        assert_eq!(project.git_common_dir.as_deref(), bare.to_str());
        assert!(project.worktree.is_none());
    }

    #[test]
    fn falls_back_for_non_git_missing_relative_and_empty_directories() {
        let temp = Temp::new();
        let projects = Projects::default();
        let plain = get(&projects, &temp.0);
        assert_eq!(plain.root, temp.0.to_str().unwrap());
        assert!(plain.git_common_dir.is_none());
        let missing = get(&projects, &temp.0.join("gone"));
        assert_eq!(missing.name, "gone");
        assert!(missing.git_common_dir.is_none());
        let relative = get(&projects, Path::new("."));
        assert!(relative.git_common_dir.is_none());
        assert_eq!(relative.root, ".");
        let deadline = Instant::now() + PROBE_TIMEOUT;
        assert!(projects.get("", deadline).is_none());
        assert!(projects.get("   ", deadline).is_none());
        let json = serde_json::to_value(plain).unwrap();
        assert!(json.get("worktree").is_none());
        assert!(json.get("git_common_dir").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_aliases_have_the_same_canonical_identity() {
        let temp = Temp::new();
        let root = temp.init("app");
        let alias = temp.0.join("alias");
        std::os::unix::fs::symlink(&root, &alias).unwrap();
        let projects = Projects::default();
        assert_eq!(get(&projects, &root), get(&projects, &alias));
    }

    #[test]
    fn caches_branch_and_negative_results_until_bounded_expiry() {
        let temp = Temp::new();
        let projects = Projects::default();
        let now = Instant::now();
        let cwd = temp.0.to_str().unwrap();
        let at = |time| {
            projects
                .get_at(cwd, time, Instant::now() + PROBE_TIMEOUT)
                .unwrap()
        };
        assert!(at(now).git_common_dir.is_none());
        run(&temp.0, &["init", "-b", "main"]);
        assert!(at(now + TTL / 2).git_common_dir.is_none());
        let initial = at(now + TTL);
        assert_eq!(initial.branch.as_deref(), Some("main"));
        run(&temp.0, &["symbolic-ref", "HEAD", "refs/heads/next"]);
        assert_eq!(at(now + TTL + TTL / 2), initial);
        assert_eq!(at(now + TTL * 2).branch.as_deref(), Some("next"));
    }

    #[test]
    fn bounds_cache_size() {
        let temp = Temp::new();
        let projects = Projects::default();
        let now = Instant::now();
        for i in 0..=CAPACITY {
            let path = temp.0.join(format!("missing-{i}"));
            projects.get_at(
                path.to_str().unwrap(),
                now + Duration::from_millis(i as u64),
                now + TTL,
            );
        }
        let cache = projects.directories.lock().unwrap();
        assert_eq!(cache.len(), CAPACITY);
        assert!(!cache.contains_key(&temp.0.join("missing-0")));
    }
}
