use super::*;
use crate::runs::CODEX_BIN_LOCK;
use crate::{ConfigStore, Homes, Search, Store};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

const SCRIPT: &str = r#"#!/bin/sh
set -eu
prompt=$(cat)
if [ "$prompt" = origin ]; then
    while [ ! -f release ]; do sleep 0.02; done
fi
if [ "$prompt" = no-id ]; then exit 0; fi
if [ "$prompt" = fork ] && [ "$2" = resume ]; then
    echo 'already has an active writer' >&2
    exit 1
fi
session=original
case "$*" in
    *' fork '*|*' forked -') session=forked ;;
esac
printf '%s:%s\n' "$prompt" "$*" >> calls
printf '{"type":"thread.started","thread_id":"%s"}\n' "$session"
if [ "$prompt" = unsaved ]; then
    echo '{"type":"item.started","item":{"type":"agent_message","id":"answer","text":"partial"}}'
    echo '{"type":"item.completed","item":{"type":"agent_message","id":"answer","text":"done"}}'
    exit 0
fi
if [ "$prompt" = wait ]; then sleep 30; fi
file="sessions/$session.jsonl"
if [ ! -f "$file" ]; then
    printf '{"type":"session_meta","payload":{"id":"%s","cwd":"%s"}}\n' "$session" "$PWD" > "$file"
fi
printf '{"type":"event_msg","payload":{"type":"user_message","message":"%s"}}\n' "$prompt" >> "$file"
if [ "$prompt" = fail ]; then exit 1; fi
"#;

struct Fixture {
    app: Arc<App>,
    dir: PathBuf,
    _lock: tokio::sync::MutexGuard<'static, ()>,
    previous_bin: Option<std::ffi::OsString>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // SAFETY: all fake Codex tests hold CODEX_BIN_LOCK.
        unsafe {
            match &self.previous_bin {
                Some(bin) => std::env::set_var("SWITCHBOARD_CODEX_BIN", bin),
                None => std::env::remove_var("SWITCHBOARD_CODEX_BIN"),
            }
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// An app that saves its runs and queues in `dir`, like the server.
fn app(dir: &std::path::Path, index: &str) -> Arc<App> {
    Arc::new(App {
        store: Store::new(Homes {
            codex: dir.to_path_buf(),
            claude: dir.to_path_buf(),
            agy: dir.to_path_buf(),
        }),
        runs: Runs::open(dir.join("runs.json")).unwrap(),
        queues: Queues::open(dir.join("queues.json")).unwrap(),
        push: crate::push::Push::open(dir.to_path_buf()).unwrap(),
        search: Search::open(&dir.join(index)).unwrap(),
        config: ConfigStore::open(dir.join("config.json")).unwrap(),
        indexing: Default::default(),
        indexed: Default::default(),
        token: String::new(),
    })
}

impl Fixture {
    async fn new() -> Self {
        let lock = CODEX_BIN_LOCK.lock().await;
        let dir = std::env::temp_dir().join(format!("switchboard-queue-{}", std::process::id()));
        fs::create_dir_all(dir.join("sessions")).unwrap();
        let script = dir.join("fake-codex");
        fs::write(&script, SCRIPT).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let app = app(&dir, "index");
        let previous_bin = std::env::var_os("SWITCHBOARD_CODEX_BIN");
        // SAFETY: serialized by CODEX_BIN_LOCK, held for the fixture's lifetime.
        unsafe { std::env::set_var("SWITCHBOARD_CODEX_BIN", script) };
        Self {
            app,
            dir,
            _lock: lock,
            previous_bin,
        }
    }

    async fn manual(&self, session: Option<&str>, prompt: &str) -> Result<RunInfo, ApiError> {
        self.app
            .queues
            .start_manual(
                &self.app,
                StartRun {
                    agent: Agent::Codex,
                    session_id: session.map(str::to_owned),
                    cwd: Some(self.dir.to_string_lossy().into_owned()),
                    prompt: prompt.into(),
                    mode: Mode::Edit,
                    model: None,
                    effort: None,
                },
            )
            .await
    }

    async fn finish(&self, id: u64) -> RunInfo {
        let run = self.app.runs.get(id).unwrap();
        let mut rx = run.subscribe();
        tokio::time::timeout(Duration::from_secs(5), async {
            while !run.finished() {
                rx.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        run.info()
    }

    async fn add(&self, run_id: u64, prompt: &str, mode: Mode) -> QueueInfo {
        let body = Enqueue {
            run_id,
            prompt: prompt.into(),
            mode,
            model: None,
            effort: None,
            request_id: prompt.into(),
        };
        enqueue(State(self.app.clone()), Json(body))
            .await
            .unwrap()
            .0
    }

    async fn patch(&self, id: u64, patch: Value) -> QueueInfo {
        let patch = serde_json::from_value(patch).unwrap();
        update(State(self.app.clone()), Path(id), Json(patch))
            .await
            .unwrap()
            .0
    }

    async fn queue(&self) -> QueueInfo {
        let mut queues = list(State(self.app.clone())).await.0;
        assert_eq!(queues.len(), 1);
        queues.pop().unwrap()
    }
}

#[tokio::test]
async fn fifo_tracks_late_id_fork_modes_base_and_retries() {
    let before = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_micros();
    let f = Fixture::new().await;
    let origin = f.manual(None, "origin").await.unwrap().id;
    let q = f.add(origin, "fork", Mode::Read).await;
    assert!(u128::from(q.id) > before && q.id < 1 << 53);
    assert_eq!(q.session_id, None);
    let retry = f.add(origin, "fork", Mode::Read).await;
    assert_eq!(retry.items.len(), 1);
    let second = f.add(origin, "second", Mode::Edit).await;
    assert_eq!(second.items[1].id, q.items[0].id + 1);
    tick(&f.app).await;
    assert_eq!(f.app.runs.list().len(), 1);
    fs::write(f.dir.join("release"), "").unwrap();
    f.finish(origin).await;
    tick(&f.app).await;
    let fork = f.finish(f.queue().await.run_id).await;
    assert_eq!(fork.base, 1);
    assert_eq!(fork.session_id.as_deref(), Some("forked"));
    let tail = f.add(fork.id, "third", Mode::Full).await;
    assert_eq!(tail.id, q.id);
    assert_eq!(tail.origin_run_id, origin);
    assert_eq!(tail.session_id, fork.session_id);
    assert_eq!(f.add(origin, "fork", Mode::Read).await.items.len(), 2);
    for (prompt, base) in [("second", 1), ("third", 2)] {
        tick(&f.app).await;
        let info = f.finish(f.queue().await.run_id).await;
        assert_eq!(info.prompt, prompt);
        assert_eq!(info.base, base);
    }
    assert!(f.add(origin, "fork", Mode::Read).await.items.is_empty());
    let calls = fs::read_to_string(f.dir.join("calls")).unwrap();
    let lines: Vec<_> = calls.lines().collect();
    assert_eq!(lines.len(), 4);
    assert!(lines[1].contains("fork:exec fork") && lines[1].contains("read-only"));
    assert!(lines[2].contains("workspace-write") && lines[2].ends_with(" forked -"));
    assert!(lines[3].contains("--dangerously-bypass-approvals-and-sandbox forked -"));
}

#[tokio::test]
async fn queued_items_keep_their_model() {
    let f = Fixture::new().await;
    let origin = f.manual(None, "start").await.unwrap().id;
    f.finish(origin).await;
    let body = |prompt: &str, model: Option<&str>| Enqueue {
        run_id: origin,
        prompt: prompt.into(),
        mode: Mode::Edit,
        model: model.map(str::to_owned),
        effort: None,
        request_id: prompt.into(),
    };
    let err = enqueue(State(f.app.clone()), Json(body("bad", Some("a b")))).await;
    assert_eq!(err.err().unwrap().0, StatusCode::BAD_REQUEST);
    for (prompt, model) in [("one", Some("m-1")), ("two", None), ("three", Some("m-3"))] {
        let _ = enqueue(State(f.app.clone()), Json(body(prompt, model)))
            .await
            .unwrap();
    }
    let q = f.queue().await;
    let value = serde_json::to_value(&q).unwrap();
    assert_eq!(value["items"][0]["model"], "m-1");
    assert!(value["items"][1].get("model").is_none());
    let edit = json!({"edit":{"id":q.items[2].id,"prompt":"three","mode":"edit","model":"m/4"}});
    f.patch(q.id, edit).await;
    for _ in 0..3 {
        tick(&f.app).await;
        f.finish(f.queue().await.run_id).await;
    }
    let calls = fs::read_to_string(f.dir.join("calls")).unwrap();
    let lines: Vec<_> = calls.lines().collect();
    assert_eq!(lines.len(), 4);
    assert!(!lines[0].contains("--model"));
    assert!(lines[1].starts_with("one:") && lines[1].contains("--model m-1 original -"));
    assert!(lines[2].starts_with("two:") && !lines[2].contains("--model"));
    assert!(lines[3].starts_with("three:") && lines[3].contains("--model m/4 original -"));
}

#[tokio::test]
async fn queued_items_keep_their_effort_and_validate() {
    let f = Fixture::new().await;
    let origin = f.manual(None, "start").await.unwrap().id;
    f.finish(origin).await;
    let body = |prompt: &str, effort: Option<&str>| Enqueue {
        run_id: origin,
        prompt: prompt.into(),
        mode: Mode::Edit,
        model: None,
        effort: effort.map(str::to_owned),
        request_id: prompt.into(),
    };
    let err = enqueue(State(f.app.clone()), Json(body("bad", Some("turbo")))).await;
    assert_eq!(err.err().unwrap().0, StatusCode::BAD_REQUEST);
    for (prompt, effort) in [("one", Some("low")), ("two", None), ("three", Some("high"))] {
        let _ = enqueue(State(f.app.clone()), Json(body(prompt, effort)))
            .await
            .unwrap();
    }
    let q = f.queue().await;
    let value = serde_json::to_value(&q).unwrap();
    assert_eq!(value["items"][0]["effort"], "low");
    assert!(value["items"][1].get("effort").is_none());
    let bad_edit: Update = serde_json::from_value(json!({
        "edit": {"id": q.items[2].id, "prompt": "three", "mode": "edit", "effort": "invalid"}
    }))
    .unwrap();
    assert_eq!(
        update(State(f.app.clone()), Path(q.id), Json(bad_edit))
            .await
            .err()
            .unwrap()
            .0,
        StatusCode::BAD_REQUEST
    );
    let edit = json!({"edit":{"id":q.items[2].id,"prompt":"three","mode":"edit","effort":"xhigh"}});
    f.patch(q.id, edit).await;
    for _ in 0..3 {
        tick(&f.app).await;
        f.finish(f.queue().await.run_id).await;
    }
    let calls = fs::read_to_string(f.dir.join("calls")).unwrap();
    let lines: Vec<_> = calls.lines().collect();
    assert_eq!(lines.len(), 4);
    assert!(!lines[0].contains("model_reasoning_effort"));
    assert!(
        lines[1].starts_with("one:")
            && lines[1].contains("-c model_reasoning_effort=\"low\" original -")
    );
    assert!(lines[2].starts_with("two:") && !lines[2].contains("model_reasoning_effort"));
    assert!(
        lines[3].starts_with("three:")
            && lines[3].contains("-c model_reasoning_effort=\"xhigh\" original -")
    );
}

#[tokio::test]
async fn worker_resumes_reported_session_without_a_saved_transcript() {
    let f = Fixture::new().await;
    let origin = f.manual(None, "unsaved").await.unwrap().id;
    f.finish(origin).await;
    assert_eq!(
        f.manual(Some("original"), "manual").await.unwrap_err().0,
        StatusCode::NOT_FOUND
    );
    f.add(origin, "queued", Mode::Read).await;
    let worker = tokio::spawn(super::worker(f.app.clone()));
    let run = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(run) = f.app.runs.get(origin + 1) {
                break run;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    worker.abort();
    let next = f.finish(run.info().id).await;
    assert_eq!(next.session_id.as_deref(), Some("original"));
    assert_eq!(next.prompt, "queued");
    assert_eq!(next.base, 2);
}

#[tokio::test]
async fn mutations_and_stop_win_during_preparation() {
    let f = Fixture::new().await;
    let origin = f.manual(None, "start").await.unwrap().id;
    f.finish(origin).await;
    f.add(origin, "one", Mode::Read).await;
    f.add(origin, "two", Mode::Read).await;
    let q = f.add(origin, "three", Mode::Read).await;
    let [a, b, c] = q.items.as_slice() else {
        panic!()
    };
    let queues = &f.app.queues;
    {
        let dispatch = queues.begin(q.id).unwrap();
        let prepared = prepare_run(f.app.clone(), dispatch.body, Some(dispatch.previous)).await;
        f.patch(
            q.id,
            json!({"remove":a.id, "move":{"id":c.id,"before":b.id}}),
        )
        .await;
        queues.commit(&f.app.runs, q.id, dispatch.item_id, prepared);
        assert_eq!(f.app.runs.list().len(), 1);
        assert_eq!(f.queue().await.items[0].id, c.id);
    }
    {
        let dispatch = queues.begin(q.id).unwrap();
        let prepared = prepare_run(f.app.clone(), dispatch.body, Some(dispatch.previous)).await;
        queues.stop(&f.app.runs, origin).unwrap();
        queues.commit(&f.app.runs, q.id, dispatch.item_id, prepared);
        assert!(f.queue().await.paused);
        assert_eq!(f.app.runs.list().len(), 1);
    }
    f.patch(q.id, json!({"paused":false,"move":{"id":c.id}}))
        .await;
    {
        let dispatch = queues.begin(q.id).unwrap();
        let prepared = prepare_run(f.app.clone(), dispatch.body, Some(dispatch.previous)).await;
        f.patch(
            q.id,
            json!({"edit":{"id":b.id,"prompt":"edited","mode":"full"}}),
        )
        .await;
        queues.commit(&f.app.runs, q.id, dispatch.item_id, prepared);
    }
    assert_eq!(f.finish(f.queue().await.run_id).await.prompt, "edited");
    assert!(
        fs::read_to_string(f.dir.join("calls"))
            .unwrap()
            .contains("--dangerously-bypass")
    );
    assert!(f.patch(q.id, json!({"clear":true})).await.items.is_empty());
    assert!(f.add(origin, "three", Mode::Read).await.items.is_empty());
}

#[tokio::test]
async fn stale_stop_interrupts_queued_successor_and_restores_head() {
    let f = Fixture::new().await;
    let origin = f.manual(None, "start").await.unwrap().id;
    f.finish(origin).await;
    let q = f.add(origin, "wait", Mode::Read).await;
    f.add(origin, "tail", Mode::Edit).await;
    tick(&f.app).await;
    let running = f.queue().await;
    assert_ne!(running.run_id, origin);
    assert_eq!(running.items[0].prompt, "tail");

    f.app.queues.stop(&f.app.runs, origin).unwrap();
    assert!(f.queue().await.paused);
    assert_eq!(f.finish(running.run_id).await.state, RunState::Stopped);
    tick(&f.app).await;
    let stopped = f.queue().await;
    assert!(stopped.paused);
    assert!(stopped.error.unwrap().contains("resume to retry"));
    assert_eq!(stopped.items[0].id, q.items[0].id);
    assert_eq!(stopped.items[1].prompt, "tail");
    assert_eq!(f.app.runs.list().len(), 2);
    let cleared = f.patch(q.id, json!({"clear":true})).await;
    assert!(cleared.paused && cleared.items.is_empty() && cleared.error.is_none());
}

#[tokio::test]
async fn stale_stop_pauses_but_does_not_interrupt_a_manual_successor() {
    let f = Fixture::new().await;
    let origin = f.manual(None, "start").await.unwrap().id;
    f.finish(origin).await;
    let q = f.add(origin, "queued", Mode::Read).await;
    f.patch(q.id, json!({"paused":true})).await;
    let manual = f.manual(Some("original"), "wait").await.unwrap();
    f.patch(q.id, json!({"paused":false})).await;

    f.app.queues.stop(&f.app.runs, origin).unwrap();
    let paused = f.queue().await;
    assert!(paused.paused);
    assert_eq!(paused.run_id, manual.id);
    assert!(!f.app.runs.get(manual.id).unwrap().stop_requested());
    f.app.queues.stop(&f.app.runs, manual.id).unwrap();
    assert_eq!(f.finish(manual.id).await.state, RunState::Stopped);
    assert_eq!(f.queue().await.items[0].id, q.items[0].id);
}

#[tokio::test]
async fn failed_and_stopped_prompts_return_to_head_until_explicit_resume() {
    let f = Fixture::new().await;
    let origin = f.manual(None, "fail").await.unwrap().id;
    f.finish(origin).await;
    let q = f.add(origin, "fail", Mode::Read).await;
    assert!(q.paused);
    f.add(origin, "tail", Mode::Edit).await;
    f.patch(q.id, json!({"paused":false})).await;
    tick(&f.app).await;
    assert_eq!(
        f.finish(f.queue().await.run_id).await.state,
        RunState::Error
    );
    tick(&f.app).await;
    let failed = f.queue().await;
    assert!(failed.paused);
    assert!(failed.error.unwrap().contains("resume to retry"));
    assert_eq!(failed.items[0].id, q.items[0].id);
    assert_eq!(f.app.runs.list().len(), 2);
    f.patch(
        q.id,
        json!({"paused":false, "edit":{"id":q.items[0].id,"prompt":"wait","mode":"read"}}),
    )
    .await;
    tick(&f.app).await;
    let running = f.queue().await;
    assert_eq!(running.items.len(), 1);
    f.app.queues.stop(&f.app.runs, running.run_id).unwrap();
    assert!(f.queue().await.paused);
    assert_eq!(f.finish(running.run_id).await.state, RunState::Stopped);
    tick(&f.app).await;
    assert_eq!(f.queue().await.items[0].prompt, "wait");
    assert_eq!(f.app.runs.list().len(), 3);
    f.patch(q.id, json!({"remove":q.items[0].id,"paused":false}))
        .await;
    tick(&f.app).await;
    assert_eq!(f.finish(f.queue().await.run_id).await.prompt, "tail");
    assert!(f.queue().await.items.is_empty());
}

#[tokio::test]
async fn missing_id_and_spawn_error_do_not_consume_or_retry() {
    let f = Fixture::new().await;
    let origin = f.manual(None, "no-id").await.unwrap().id;
    f.finish(origin).await;
    let missing = f.add(origin, "pending", Mode::Edit).await;
    tick(&f.app).await;
    assert!(missing.paused && missing.error.is_some());
    assert_eq!(f.queue().await.items.len(), 1);
    let empty = f
        .patch(missing.id, json!({"remove":missing.items[0].id}))
        .await;
    assert!(empty.paused && empty.items.is_empty() && empty.error.is_none());
    let another = f.manual(None, "start").await.unwrap().id;
    f.finish(another).await;
    let q = f.add(another, "next", Mode::Read).await;
    let script = f.dir.join("fake-codex");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o644)).unwrap();
    tick(&f.app).await;
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    tick(&f.app).await;
    let failed = f.add(another, "next", Mode::Read).await;
    assert!(failed.paused && failed.error.unwrap().contains("Cannot start"));
    assert_eq!(failed.items[0].id, q.items[0].id);
    assert_eq!(f.app.runs.list().len(), 2);
    f.patch(q.id, json!({"paused":false})).await;
    tick(&f.app).await;
    let next = f.app.runs.list()[0].id;
    assert_eq!(f.finish(next).await.prompt, "next");
}

#[tokio::test]
async fn manual_and_queued_starts_share_a_session_reservation() {
    let f = Fixture::new().await;
    let origin = f.manual(None, "start").await.unwrap().id;
    f.finish(origin).await;
    let q = f.add(origin, "queued", Mode::Read).await;
    assert_eq!(
        f.manual(Some("original"), "manual").await.unwrap_err().0,
        StatusCode::CONFLICT
    );
    {
        let _dispatch = f.app.queues.begin(q.id).unwrap();
        f.patch(q.id, json!({"paused":true})).await;
        assert_eq!(
            f.manual(Some("original"), "manual").await.unwrap_err().0,
            StatusCode::CONFLICT
        );
    }
    let manual = f.manual(Some("original"), "manual").await.unwrap();
    f.finish(manual.id).await;
    assert_eq!(f.queue().await.run_id, manual.id);
    f.patch(q.id, json!({"paused":false})).await;
    tick(&f.app).await;
    let queued = f.finish(f.queue().await.run_id).await;
    assert_eq!(queued.prompt, "queued");
    assert_eq!(queued.base, 2);
}

#[tokio::test]
async fn queues_survive_restart_paused_and_never_replay() {
    let mut f = Fixture::new().await;
    let origin = f.manual(None, "start").await.unwrap().id;
    f.finish(origin).await;
    let q = f.add(origin, "wait", Mode::Read).await;
    f.patch(q.id, json!({"paused":false})).await;
    let tail = f.add(origin, "tail", Mode::Full).await;
    tick(&f.app).await;
    let sent = f.queue().await;
    assert_eq!(sent.items.len(), 1);
    let calls = fs::read_to_string(f.dir.join("calls")).unwrap();

    // Restart while the queued "wait" run is still running.
    let old = std::mem::replace(&mut f.app, app(&f.dir, "index-restarted"));
    let restored = f.queue().await;
    assert!(restored.paused && restored.restored);
    assert!(restored.error.as_deref().unwrap().contains("restart"));
    let ids: Vec<u64> = restored.items.iter().map(|i| i.id).collect();
    assert_eq!(ids, [q.items[0].id, tail.items[1].id]);
    assert_eq!(restored.items[0].prompt, "wait");
    assert_eq!(restored.items[1].mode, Mode::Full);
    let interrupted = f.app.runs.get(sent.run_id).unwrap().info();
    assert_eq!(interrupted.state, RunState::Error);
    assert!(interrupted.detail.unwrap().contains("restarted"));
    old.runs.get(sent.run_id).unwrap().stop();
    drop(old);

    for _ in 0..3 {
        tick(&f.app).await;
    }
    assert_eq!(fs::read_to_string(f.dir.join("calls")).unwrap(), calls);
    assert_eq!(f.app.runs.list().len(), 2);
    assert!(f.queue().await.paused);

    // New IDs continue after the restored ones.
    let next = f.add(sent.run_id, "next", Mode::Edit).await;
    assert!(next.items[2].id > ids[1]);
    let run = f.manual(None, "start").await.unwrap();
    assert!(run.id > sent.run_id);
    f.finish(run.id).await;

    let resumed = f
        .patch(q.id, json!({"remove":ids[0], "paused":false}))
        .await;
    assert!(!resumed.restored && resumed.error.is_none());
    tick(&f.app).await;
    assert_eq!(f.finish(f.queue().await.run_id).await.prompt, "tail");
}
