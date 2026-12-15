//! Read-only Git changes of a session directory: status and per-file diffs.
//! Never stages, commits, or writes to the repository.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::Serialize;

const TIMEOUT: Duration = Duration::from_secs(5);
/// Maximum bytes of `git status` output.
const STATUS_CAP: usize = 512 * 1024;
/// Maximum bytes of one diff.
const DIFF_CAP: usize = 256 * 1024;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct FileChange {
    /// Path relative to the repository root.
    pub path: String,
    /// `modified`, `added`, `deleted`, `renamed`, `copied`, `type changed`,
    /// `conflicted`, or `untracked`.
    pub status: &'static str,
    /// Old path of a rename or copy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Changes {
    /// False when the directory is not in a Git work tree.
    pub git: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    pub files: Vec<FileChange>,
    /// True when the status output was too large and the list is incomplete.
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
pub struct Diff {
    pub path: String,
    pub diff: String,
    /// True when the diff was too large and is cut at the end.
    pub truncated: bool,
}

struct Captured {
    stdout: Vec<u8>,
    code: Option<i32>,
    truncated: bool,
}

/// Run git with argv (no shell), a timeout, and a cap on the output size.
fn git(directory: &Path, args: &[&str], cap: usize) -> Result<Captured, String> {
    let mut child = Command::new("git")
        .current_dir(directory)
        // Do not run an fsmonitor program or an external diff/textconv tool.
        .args(["-c", "core.fsmonitor=false", "-c", "core.quotepath=off"])
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_NAMESPACE")
        .env_remove("GIT_CEILING_DIRECTORIES")
        .env_remove("GIT_EXTERNAL_DIFF")
        // `git status` must not refresh and write the index.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Cannot run git: {e}"))?;
    let deadline = Instant::now() + TIMEOUT;
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.take(cap as u64 + 1).read_to_end(&mut buf);
        let _ = tx.send(buf);
    });
    let fail = |child: &mut std::process::Child| {
        let _ = child.kill();
        let _ = child.wait();
        Err("git did not finish in time.".to_string())
    };
    let Ok(mut stdout) = rx.recv_timeout(TIMEOUT) else {
        return fail(&mut child);
    };
    let truncated = stdout.len() > cap;
    if truncated {
        stdout.truncate(cap);
        let _ = child.kill();
    }
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return Ok(Captured {
                    stdout,
                    code: status.code(),
                    truncated,
                });
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(2)),
            _ => return fail(&mut child),
        }
    }
}

/// The root of the work tree that contains `cwd`, or None for a non-Git directory.
fn toplevel(cwd: &Path) -> Result<Option<String>, String> {
    if !cwd.is_absolute() || !cwd.is_dir() {
        return Err("The session directory does not exist.".to_string());
    }
    let out = git(cwd, &["rev-parse", "--show-toplevel"], 4096)?;
    if out.code != Some(0) {
        return Ok(None);
    }
    let root = String::from_utf8_lossy(&out.stdout).trim_end().to_string();
    Ok((!root.is_empty()).then_some(root))
}

/// The changed, added, deleted, and untracked files of the session directory.
pub fn status(cwd: &Path) -> Result<Changes, String> {
    let Some(root) = toplevel(cwd)? else {
        return Ok(Changes {
            git: false,
            root: None,
            files: Vec::new(),
            truncated: false,
        });
    };
    let out = git(
        Path::new(&root),
        &[
            "status",
            "--porcelain=v2",
            "-z",
            "--untracked-files=all",
        ],
        STATUS_CAP,
    )?;
    if out.code != Some(0) && !out.truncated {
        return Err("git status failed.".to_string());
    }
    let mut files = parse_status(&out.stdout);
    // The last record of cut output is possibly incomplete.
    if out.truncated {
        files.pop();
    }
    Ok(Changes {
        git: true,
        root: Some(root),
        files,
        truncated: out.truncated,
    })
}

/// Parse `git status --porcelain=v2 -z` output.
fn parse_status(bytes: &[u8]) -> Vec<FileChange> {
    let mut files = Vec::new();
    let mut records = bytes
        .split(|b| *b == 0)
        .map(|r| String::from_utf8_lossy(r).into_owned());
    while let Some(record) = records.next() {
        let (Some(kind), Some(rest)) = (record.get(..2), record.get(2..)) else {
            continue;
        };
        let file = match kind {
            "1 " => rest.splitn(8, ' ').nth(7).map(|path| FileChange {
                path: path.to_string(),
                status: ordinary(rest),
                from: None,
            }),
            "2 " => rest.splitn(9, ' ').nth(8).map(|path| {
                let renamed = rest.get(..2).is_some_and(|xy| xy.contains('R'));
                FileChange {
                    path: path.to_string(),
                    status: if renamed { "renamed" } else { "copied" },
                    from: records.next(),
                }
            }),
            "u " => rest.splitn(10, ' ').nth(9).map(|path| FileChange {
                path: path.to_string(),
                status: "conflicted",
                from: None,
            }),
            "? " => Some(FileChange {
                path: rest.to_string(),
                status: "untracked",
                from: None,
            }),
            _ => None,
        };
        files.extend(file);
    }
    files
}

/// Status of an ordinary entry from its `XY` field, compared with HEAD.
fn ordinary(rest: &str) -> &'static str {
    let xy: Vec<char> = rest.chars().take(2).collect();
    let has = |c| xy.contains(&c);
    if has('D') {
        "deleted"
    } else if xy.first() == Some(&'A') {
        "added"
    } else if has('T') {
        "type changed"
    } else {
        "modified"
    }
}

/// The unified diff of one changed file against HEAD. Untracked files show as
/// all-added. `path` must be in the current status, so that a client cannot
/// read other files.
pub fn diff(cwd: &Path, path: &str) -> Result<Diff, String> {
    let changes = status(cwd)?;
    let root = changes
        .root
        .ok_or_else(|| "The session directory is not a Git repository.".to_string())?;
    let root = Path::new(&root);
    let file = changes
        .files
        .iter()
        .find(|f| f.path == path)
        .ok_or_else(|| format!("`{path}` has no changes."))?;
    let common = ["--no-color", "--no-ext-diff", "--no-textconv", "-M"];
    let out = if file.status == "untracked" {
        let mut args = vec!["diff", "--no-index"];
        args.extend(common);
        args.extend(["--", "/dev/null", path]);
        git(root, &args, DIFF_CAP)?
    } else {
        let base = base(root)?;
        let mut args = vec!["diff"];
        args.extend(common);
        args.extend([base.as_str(), "--", path]);
        if let Some(from) = &file.from {
            args.push(from);
        }
        git(root, &args, DIFF_CAP)?
    };
    // `diff --no-index` exits with 1 when the files differ.
    if !out.truncated && !matches!(out.code, Some(0 | 1)) {
        return Err("git diff failed.".to_string());
    }
    Ok(Diff {
        path: path.to_string(),
        diff: String::from_utf8_lossy(&out.stdout).into_owned(),
        truncated: out.truncated,
    })
}

/// HEAD, or the empty tree in a repository with no commits.
fn base(root: &Path) -> Result<String, String> {
    let head = git(root, &["rev-parse", "--verify", "--quiet", "HEAD"], 4096)?;
    if head.code == Some(0) {
        return Ok("HEAD".to_string());
    }
    let empty = git(root, &["hash-object", "-t", "tree", "/dev/null"], 4096)?;
    Ok(String::from_utf8_lossy(&empty.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "switchboard-changes-{}-{}",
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
            .env_remove("GIT_INDEX_FILE")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn repo() -> Temp {
        let temp = Temp::new();
        run(&temp.0, &["init", "-b", "main"]);
        fs::write(temp.0.join("kept.txt"), "one\ntwo\n").unwrap();
        fs::write(temp.0.join("gone.txt"), "bye\n").unwrap();
        fs::write(temp.0.join("old name.txt"), "same\n").unwrap();
        run(&temp.0, &["add", "."]);
        run(&temp.0, &["commit", "-m", "Initial"]);
        temp
    }

    fn statuses(changes: &Changes) -> Vec<(&str, &str)> {
        let mut list: Vec<_> = changes
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.status))
            .collect();
        list.sort();
        list
    }

    #[test]
    fn lists_changes_and_diffs_without_writing() {
        let temp = repo();
        let root = &temp.0;
        fs::write(root.join("kept.txt"), "one\nTWO\n").unwrap();
        fs::remove_file(root.join("gone.txt")).unwrap();
        fs::create_dir_all(root.join("src/deep")).unwrap();
        fs::write(root.join("src/deep/new file.rs"), "fn main() {}\n").unwrap();
        fs::write(root.join("staged.txt"), "staged\n").unwrap();
        run(root, &["add", "staged.txt"]);
        let index = fs::read(root.join(".git/index")).unwrap();

        // From a nested directory: paths stay relative to the repository root.
        let changes = status(&root.join("src")).unwrap();
        assert!(changes.git);
        assert_eq!(changes.root.as_deref(), root.to_str());
        assert!(!changes.truncated);
        assert_eq!(
            statuses(&changes),
            [
                ("gone.txt", "deleted"),
                ("kept.txt", "modified"),
                ("src/deep/new file.rs", "untracked"),
                ("staged.txt", "added"),
            ]
        );

        let kept = diff(root, "kept.txt").unwrap();
        assert!(kept.diff.contains("-two\n+TWO\n"), "{}", kept.diff);
        assert!(!kept.truncated);
        let new = diff(root, "src/deep/new file.rs").unwrap();
        assert!(new.diff.contains("+fn main() {}"), "{}", new.diff);
        assert!(diff(root, "gone.txt").unwrap().diff.contains("-bye"));
        assert!(diff(root, "staged.txt").unwrap().diff.contains("+staged"));

        // Read-only: the index and staged state do not change.
        assert_eq!(fs::read(root.join(".git/index")).unwrap(), index);
        assert_eq!(statuses(&status(root).unwrap()).len(), 4);
    }

    #[test]
    fn refuses_paths_that_are_not_changed() {
        let temp = repo();
        fs::write(temp.0.join("secret.txt"), "x").unwrap();
        run(&temp.0, &["add", "secret.txt"]);
        run(&temp.0, &["commit", "-m", "Secret"]);
        assert!(diff(&temp.0, "secret.txt").is_err());
        assert!(diff(&temp.0, "../outside.txt").is_err());
        assert!(diff(&temp.0, "/etc/passwd").is_err());
        assert!(diff(&temp.0, "--output=/tmp/x").is_err());
    }

    #[test]
    fn reports_renames_with_the_old_path() {
        let temp = repo();
        run(&temp.0, &["mv", "old name.txt", "new name.txt"]);
        let changes = status(&temp.0).unwrap();
        assert_eq!(statuses(&changes), [("new name.txt", "renamed")]);
        assert_eq!(changes.files[0].from.as_deref(), Some("old name.txt"));
        let d = diff(&temp.0, "new name.txt").unwrap();
        assert!(d.diff.contains("rename from old name.txt"), "{}", d.diff);
        let parsed = parse_status(
            b"2 R. N... 100644 100644 100644 abc abc R100 new name.txt\0old name.txt\0? x\0",
        );
        assert_eq!(
            parsed,
            [
                FileChange {
                    path: "new name.txt".into(),
                    status: "renamed",
                    from: Some("old name.txt".into()),
                },
                FileChange {
                    path: "x".into(),
                    status: "untracked",
                    from: None,
                },
            ]
        );
    }

    #[test]
    fn handles_repositories_without_commits() {
        let temp = Temp::new();
        run(&temp.0, &["init", "-b", "main"]);
        fs::write(temp.0.join("a.txt"), "a\n").unwrap();
        run(&temp.0, &["add", "a.txt"]);
        let changes = status(&temp.0).unwrap();
        assert_eq!(statuses(&changes), [("a.txt", "added")]);
        assert!(diff(&temp.0, "a.txt").unwrap().diff.contains("+a"));
    }

    #[test]
    fn truncates_large_diffs() {
        let temp = repo();
        let big = "line of text\n".repeat(DIFF_CAP / 4);
        fs::write(temp.0.join("big.txt"), &big).unwrap();
        let d = diff(&temp.0, "big.txt").unwrap();
        assert!(d.truncated);
        assert_eq!(d.diff.len(), DIFF_CAP);
    }

    #[test]
    fn non_git_and_missing_directories() {
        let temp = Temp::new();
        let changes = status(&temp.0).unwrap();
        assert!(!changes.git);
        assert!(changes.files.is_empty());
        assert!(diff(&temp.0, "a").is_err());
        assert!(status(&temp.0.join("gone")).is_err());
        assert!(status(Path::new("relative")).is_err());
    }
}
