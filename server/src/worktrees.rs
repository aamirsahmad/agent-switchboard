//! Switchboard-created Git worktrees for isolated sessions.
//!
//! The server only adds a branch and a worktree. It never removes worktrees or
//! branches: the person runs `git worktree remove <path>` when done.
//!
//! Location rule for a new worktree with branch `feature/x` (slug `feature-x`):
//! - A repository whose git directory is its own root (a bare clone such as
//!   `repo/.bare` with checkouts `repo/main`, `repo/fix`) already uses a
//!   sibling layout. The new worktree goes next to the git directory:
//!   `repo/feature-x`.
//! - Otherwise it goes in a sibling directory of the main checkout:
//!   `<repo-dir>-worktrees/feature-x`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::projects::Project;
use crate::{ApiError, App, AppState, bad, dirs};

/// `git worktree add` checks out every file. Large repositories need time.
const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Created {
    pub path: String,
    pub branch: String,
    /// Commit ID of the base ref.
    pub base: String,
}

/// The directory that holds new worktrees of `project`. None for a non-git directory.
pub fn location(project: &Project) -> Option<PathBuf> {
    let common = Path::new(project.git_common_dir.as_deref()?);
    let root = Path::new(&project.root);
    if root == common {
        return common.parent().map(Path::to_path_buf);
    }
    let name = root.file_name()?.to_string_lossy();
    Some(root.parent()?.join(format!("{name}-worktrees")))
}

/// One path segment for a branch name: `feature/x` becomes `feature-x`.
pub fn slug(branch: &str) -> String {
    branch.replace('/', "-")
}

/// Add branch `branch` at `base` (default: HEAD of `cwd`) in a new worktree.
pub fn create(cwd: &Path, project: &Project, branch: &str, base: &str) -> Result<Created, String> {
    let deadline = Instant::now() + TIMEOUT;
    let branch = branch.trim();
    // Arguments that start with `-` would be read as options.
    if branch.is_empty() || branch.starts_with('-') {
        return Err(format!("`{branch}` is not a valid branch name."));
    }
    let valid = git(cwd, &["check-ref-format", "--branch", branch], deadline)?;
    // `--branch` also expands `@{-1}`. Accept only a literal name.
    if !valid.status.success() || String::from_utf8_lossy(&valid.stdout).trim() != branch {
        return Err(format!("`{branch}` is not a valid branch name."));
    }
    let base = match base.trim() {
        "" => "HEAD",
        base => base,
    };
    if base.starts_with('-') {
        return Err(format!("Base `{base}` is not a commit."));
    }
    let commit = git(
        cwd,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{base}^{{commit}}"),
        ],
        deadline,
    )?;
    if !commit.status.success() {
        return Err(format!("Base `{base}` is not a commit."));
    }
    let commit = String::from_utf8_lossy(&commit.stdout).trim().to_string();
    let reference = format!("refs/heads/{branch}");
    if git(
        cwd,
        &["show-ref", "--verify", "--quiet", &reference],
        deadline,
    )?
    .status
    .success()
    {
        return Err(format!("Branch `{branch}` already exists."));
    }
    let Some(dir) = location(project) else {
        return Err("The directory is not in a Git repository.".to_string());
    };
    let path = dir.join(slug(branch));
    let text = path.to_string_lossy().into_owned();
    if path.symlink_metadata().is_ok() {
        return Err(format!("The path `{text}` already exists."));
    }
    let added = git(
        cwd,
        &["worktree", "add", "-b", branch, &text, &commit],
        deadline,
    )?;
    if !added.status.success() {
        let error = String::from_utf8_lossy(&added.stderr);
        return Err(format!("git worktree add failed: {}", error.trim()));
    }
    Ok(Created {
        path: text,
        branch: branch.to_string(),
        base: commit,
    })
}

fn git(directory: &Path, args: &[&str], deadline: Instant) -> Result<Output, String> {
    let mut child = Command::new("git")
        .current_dir(directory)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Cannot run git: {e}"))?;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                return child
                    .wait_with_output()
                    .map_err(|e| format!("Cannot run git: {e}"));
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("git {} timed out.", args[0]));
            }
        }
    }
}

/// The repository of `cwd`, if the server may add worktrees to it: the
/// directory is inside the home directory (as directory completion offers),
/// or it shares a repository with a known session or run.
fn known_repo(app: &App, cwd: &str) -> Result<(String, Project), ApiError> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| bad("HOME is not set."))?;
    let cwd = dirs::normalize_cwd(cwd, &home);
    let canonical = std::fs::canonicalize(&cwd)
        .map_err(|_| bad(format!("The directory `{cwd}` does not exist.")))?;
    let project = app
        .store
        .project(&cwd)
        .filter(|p| p.git_common_dir.is_some())
        .ok_or_else(|| bad("The directory is not in a Git repository."))?;
    let same = |p: Option<Project>| p.is_some_and(|p| p.git_common_dir == project.git_common_dir);
    let in_home = std::fs::canonicalize(&home).is_ok_and(|home| canonical.starts_with(home));
    let known = in_home
        || app
            .indexed
            .read()
            .unwrap()
            .values()
            .any(|s| same(s.project.clone()))
        || app
            .runs
            .list()
            .iter()
            .any(|run| same(app.store.project(&run.cwd)));
    if !known {
        return Err(bad("Switchboard does not know this repository."));
    }
    Ok((cwd, project))
}

#[derive(Deserialize)]
pub struct InspectQuery {
    cwd: String,
}

/// Repository facts for the new-session form. `null` for a directory that
/// cannot get a Switchboard worktree.
pub async fn inspect(State(app): AppState, Query(q): Query<InspectQuery>) -> Json<Value> {
    let info = tokio::task::spawn_blocking(move || {
        let (_, project) = known_repo(&app, &q.cwd).ok()?;
        let dir = location(&project)?;
        Some(json!({ "project": project, "dir": dir }))
    })
    .await
    .ok()
    .flatten();
    Json(info.unwrap_or(Value::Null))
}

#[derive(Deserialize)]
pub struct CreateRequest {
    cwd: String,
    branch: String,
    #[serde(default)]
    base: String,
}

pub async fn add(
    State(app): AppState,
    Json(body): Json<CreateRequest>,
) -> Result<Json<Created>, ApiError> {
    tokio::task::spawn_blocking(move || {
        let (cwd, project) = known_repo(&app, &body.cwd)?;
        let created = create(Path::new(&cwd), &project, &body.branch, &body.base).map_err(bad)?;
        app.config.add_worktree(&created.path).map_err(bad)?;
        Ok(Json(created))
    })
    .await
    .map_err(|e| bad(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::Projects;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "switchboard-worktrees-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(fs::canonicalize(path).unwrap())
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn run(directory: &Path, args: &[&str]) -> String {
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
        String::from_utf8(output.stdout).unwrap().trim().to_string()
    }

    fn repo(temp: &Temp) -> (PathBuf, Project) {
        let root = temp.0.join("app");
        fs::create_dir_all(&root).unwrap();
        run(&root, &["init", "-b", "main"]);
        run(&root, &["commit", "--allow-empty", "-m", "Initial"]);
        let project = Projects::default()
            .get(
                root.to_str().unwrap(),
                Instant::now() + Duration::from_secs(5),
            )
            .unwrap();
        (root, project)
    }

    #[test]
    fn creates_branch_and_sibling_worktree_at_head_or_base() {
        let temp = Temp::new();
        let (root, project) = repo(&temp);
        let first = run(&root, &["rev-parse", "HEAD"]);
        run(&root, &["commit", "--allow-empty", "-m", "Second"]);
        let head = run(&root, &["rev-parse", "HEAD"]);
        // Dirty state does not matter.
        fs::write(root.join("dirty.txt"), "x").unwrap();

        let created = create(&root, &project, "agent/one", "").unwrap();
        let expected = temp.0.join("app-worktrees/agent-one");
        assert_eq!(created.path, expected.to_str().unwrap());
        assert_eq!(created.branch, "agent/one");
        assert_eq!(created.base, head);
        assert_eq!(run(&expected, &["rev-parse", "HEAD"]), head);
        assert_eq!(run(&expected, &["branch", "--show-current"]), "agent/one");
        assert!(!expected.join("dirty.txt").exists());

        let older = create(&root, &project, "agent/two", "main~1").unwrap();
        assert_eq!(older.base, first);
    }

    #[test]
    fn reports_clear_errors() {
        let temp = Temp::new();
        let (root, project) = repo(&temp);
        for name in ["", "-x", "bad..name", "@{-1}", "a b"] {
            let error = create(&root, &project, name, "").unwrap_err();
            assert!(error.contains("not a valid branch name"), "{name}: {error}");
        }
        let error = create(&root, &project, "ok", "--all").unwrap_err();
        assert!(error.contains("is not a commit"), "{error}");
        let error = create(&root, &project, "ok", "missing").unwrap_err();
        assert!(error.contains("is not a commit"), "{error}");
        let error = create(&root, &project, "main", "").unwrap_err();
        assert_eq!(error, "Branch `main` already exists.");
        fs::create_dir_all(temp.0.join("app-worktrees/taken")).unwrap();
        let error = create(&root, &project, "taken", "").unwrap_err();
        assert!(error.contains("already exists"), "{error}");
        // A failed attempt creates no branch.
        assert!(run(&root, &["branch", "--list", "taken"]).is_empty());
    }

    #[test]
    fn bare_clone_layout_keeps_worktrees_as_siblings() {
        let temp = Temp::new();
        let (root, _) = repo(&temp);
        let bare = temp.0.join("platform/.bare");
        run(
            &temp.0,
            &[
                "clone",
                "--bare",
                root.to_str().unwrap(),
                bare.to_str().unwrap(),
            ],
        );
        let checkout = temp.0.join("platform/main");
        run(
            &bare,
            &["worktree", "add", checkout.to_str().unwrap(), "main"],
        );
        let project = Projects::default()
            .get(
                checkout.to_str().unwrap(),
                Instant::now() + Duration::from_secs(5),
            )
            .unwrap();
        assert_eq!(location(&project), Some(temp.0.join("platform")));
        let created = create(&checkout, &project, "fix/it", "").unwrap();
        assert_eq!(
            created.path,
            temp.0.join("platform/fix-it").to_str().unwrap()
        );
    }

    #[test]
    fn location_needs_a_repository() {
        let project = Project {
            root: "/tmp/plain".into(),
            name: "plain".into(),
            branch: None,
            worktree: None,
            git_common_dir: None,
        };
        assert_eq!(location(&project), None);
        assert_eq!(slug("a/b/c"), "a-b-c");
    }
}
