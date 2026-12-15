# Quality-of-Life Tasks

Last reviewed: December 15, 2026.

This tracker covers the 18 proposed Orca/Rex-inspired features and later
additions (19+). Status reflects the source in this repository.

## Status Summary

| Status | Count | Task IDs |
| --- | ---: | --- |
| Done | 19 | 1–19 |
| Partial | 0 | — |
| Not started | 0 | — |

- **Done:** The requested workflow is implemented, subject to the limitations below.
- **Partial:** Some requested capabilities exist; the remaining work is identified.
- **Not started:** The requested workflow is not implemented. Related infrastructure
  or read-only information alone does not count as the feature.

## Quick Wins

| # | Feature | Status | Intended behavior | Current implementation and remaining work |
| --- | --- | --- | --- | --- |
| 1 | Resume where you left off | **Done** | Preserve each session's draft, scroll position, and expanded tool calls across navigation and refresh. | Browser-local drafts and permission modes, message-anchor restoration, and tool expansion state are implemented. Failed sends retain text; successful sends preserve follow-ups typed while the request was pending. |
| 2 | Jump to unread | **Done** | Open at unseen responses, show a New messages divider, and avoid forced scrolling while reading. | Read markers, the divider, and Jump to unread are implemented. An earlier reading position is preserved when appropriate; Latest opts back into following output. Opening a search result does not automatically review the latest run. |
| 3 | Rename, archive, and tags | **Done** | Give sessions meaningful names, hide finished work without deleting transcripts, and tag sessions with labels such as review, incident, or experiment. | Archive, rename, and tags are browser-local metadata. Rename from the palette ("Rename session") or the chat header; clearing restores the derived title. Tags are edited from the palette ("Edit tags") and show as `#tag` chips on rows and in the chat header. Palette and session-list search match custom names and tags; `#tag` filters by tag. **Limit:** not verified in a browser. |
| 4 | Project grouping | **Done** | Group sessions by repository and branch/worktree, and remember collapsed sections. | Optional Projects view uses Git common-directory identity to group linked worktrees. Branch/worktree sections and collapse preferences are saved locally. Non-Git directories have a fallback group. The homepage defaults to Recent, newest-to-oldest by activity. |
| 5 | Command palette actions | **Done** | Extend Cmd+K beyond switching with pin, archive, copy resume command, start in the same directory, and next-attention actions. | Cmd+K / Ctrl+K supports Sessions, Actions, and Archived modes. Type `>` for actions. Includes pin/unpin, archive/restore, copy resume command, new session with the same agent/directory, next attention, home, and settings. |
| 6 | Useful session previews | **Done** | Show the last answer or current tool action, elapsed run time, and last activity time without opening the chat. | Rows show status, model/effort, and last-activity age. Running rows add a ticking elapsed timer (one shared clock) and the current tool line; other rows show a one-line last-answer preview (server `last_answer`, from the cached tail read). Search snippets take priority over the preview. **Limits:** previews appear in the main session list only, not pinned cards, the palette, or attention lists; not verified in a browser. |
| 7 | Search that lands on the match | **Done** | Open the matching message, highlight it, and navigate to previous/next matches instead of landing at the session's end. | Full-text results carry the query and snippet hints into chat. Matching messages have highlighted excerpts and previous/next navigation. Matching hidden reasoning/tool inputs are revealed. Title-only hits report when no transcript message matches. |

## Higher-Value Additions

| # | Feature | Status | Intended behavior | Current implementation and remaining work |
| --- | --- | --- | --- | --- |
| 8 | An actionable attention inbox | **Done** | Separate Question, Approval needed, Failed, and Ready for review; support next-item navigation, snooze, and mark-unread using reported agent states. | Needs attention and the bell popover group items by category (Question, Approval needed, Failed, Ready for review) with the pending summary or failure detail. Next attention follows category priority, then recency. Snooze (1 h, 4 h, until tomorrow 09:00) ends early on new activity; snoozes are browser-local. Mark as unread is a palette action for the open chat. **Limits:** Question/Approval cover only Claude `AskUserQuestion` and `ExitPlanMode` (see task E gap); no mark-unread button on session rows; not verified in a browser. |
| 9 | Model and effort controls | **Done** | Select the model and reasoning effort for the next prompt, and save per-project presets such as Quick fix and Deep review, separately from permissions. | Model selection is task 19. The composer and new-session form add a reasoning-effort selector, separate from permission mode, stored per session draft and kept per queued item. The server validates effort per agent and passes Claude `--effort`, Codex `-c model_reasoning_effort=…` (exec, resume, fork retry), and agy `--effort`. Presets ({model, effort, mode}) are saved per project in server config (`git:<common dir>` or `cwd:<root>`), with apply, save, and delete in a composer picker. **Limits:** the queue editor cannot change an item's effort; not verified in a browser. |
| 10 | Prompt queue | **Done** | Compose follow-ups while an agent works; reorder, edit, or cancel them; choose automatic sending versus keeping a draft. | Queue explicitly opts into FIFO sending after success; leaving text unsubmitted keeps a saved draft. Each item retains its permission mode. Server-managed queues support edit, reorder, remove, pause, and resume, and continue after the browser closes. Editing pauses dispatch; failure or Stop pauses the queue for explicit retry/review. |
| 11 | Changed-files review | **Done** | Provide a compact Files panel with diffs, test results, and a way to send review feedback to the agent. | A Files toggle in the chat header opens a panel with the session directory's Git changes (status letters, Refresh) and per-file diffs. The server reads Git without writing (argv only, 5 s timeout, size caps, truncation flagged) and diffs only paths in the current status list. "Comment" on a file or a line number inserts `path:42 — ` into the composer. The latest test-runner tool call from the transcript shows its command, state, and last lines. **Limits:** no automatic refresh when a run ends; no numeric exit codes (transcripts do not report them); removed lines cannot be commented on; a brand-new run shows the panel after its session ID is saved; not verified in a browser. |
| 12 | Open in terminal/editor | **Done** | Copy an exact resume command or open a supported terminal/editor in the session directory. | Palette actions: Copy resume command, Copy path, Open in terminal, Resume in terminal, and Open in VS Code / Cursor / Zed (URL deep links). On macOS the server opens Terminal, iTerm, Ghostty, or WezTerm in the session directory (`open -a`, argv only; the directory comes from the known session). Resume in Terminal/iTerm uses `osascript` with the command passed as an argument; Ghostty/WezTerm open the directory and the UI copies the command. Settings choose the terminal and editors. Mobile and remote browsers get only the copy actions, unless remote editor links are enabled. **Limits:** macOS only for native launch; first use may need macOS Automation permission; not verified end to end. |
| 13 | Selective push notifications | **Done** | Notify for questions, failures, or selected sessions, with quiet hours, mute controls, and deep links to relevant results. | Web Push with a server VAPID key (`vapid.key`, mode 0600) and subscriptions in `push.json`. Switchboard-started runs notify on a new question/approval, failure, or completion. Settings: Enable button (permission requested on click), status, categories (default Question, Approval needed, Failed), quiet hours. Palette: mute or follow a session. Clicking opens the chat. Payloads carry only a truncated title and a one-line summary. Without Web Push, a secure origin falls back to in-page notifications while the app is open. **Limits:** no real push delivered in testing; plain `http://` on a LAN gets no notifications; agents started outside Switchboard notify only through the in-page fallback; push titles use transcript titles, not custom names; adds the `web-push` crate (links system OpenSSL). |
| 19 | Switch model | **Done** | Change the model of an existing session for its next prompt, and choose the model when starting a new session. | Composer and new-session form have a model field (free text plus suggestions from `config.json` `models`), remembered per session browser-locally. The server validates the ID and passes `--model` to Claude, Codex (`exec`, `resume`, fork retry), and agy. Queued items keep their model. **Limits:** the queue editor cannot change an item's model; the UI layout is not verified in a browser. |

## Bigger Additions

| # | Feature | Status | Intended behavior | Current implementation and remaining work |
| --- | --- | --- | --- | --- |
| 14 | Durable run history | **Done** | Preserve outcomes, model settings, and review state across server restarts, without automatically rerunning prompts. | Run metadata (prompt, mode, model, effort, state, detail, times, usage; last 500) is saved to `runs.json`; pending queues to `queues.json`, both in the config directory with atomic writes. On restart, runs that were running show as Failed ("Server restarted while running."), run IDs continue, and queues load paused with "Paused after server restart". Review markers stay browser-local but still match because run keys (`started:id`) are stable. Nothing is replayed. **Limits:** event streams are not saved (transcripts hold them); an unreadable `runs.json`/`queues.json` stops startup (delete the file to recover); enqueue retry dedupe is not saved. |
| 15 | Worktree-aware launch | **Done** | Create an isolated branch/worktree for a new session, record its association, and warn about concurrent agents modifying the same checkout. | The new-session form offers "Start in a new worktree" for Git directories (branch, base ref, path preview). The server validates the branch, then runs `git worktree add` (argv only, timeout) at `<repo-dir>-worktrees/<branch-slug>`, or beside the checkout for bare layouts. It records the path in config. Rows show a "worktree" badge. The chat and new-session form warn when another live run uses the same worktree root. Cleanup is manual: a copyable `git worktree remove` command. **Limits:** association is by worktree path, not session ID; only repos inside `$HOME` or already known to Switchboard are allowed; not verified in a browser. |
| 16 | Compare two sessions | **Done** | Compare two approaches or implementation/review sessions side-by-side on desktop, with an A/B toggle on mobile. | `/compare?a=<agent>:<id>&b=<agent>:<id>` shows two independent chat panes (own transcript, composer, scroll, Files panel) side by side at md and up, and an A/B toggle below md with both panes kept mounted. Each pane shows an A/B badge; the composer placeholder names the target session. Palette actions and Ctrl+C act on the focused pane. Entry point: the palette action "Compare with…". **Limits:** saved sessions only (not unsaved runs); no touch entry point on mobile (palette needs a keyboard, or use the URL); thoughts/tools toggles are global; not verified in a browser. |
| 17 | Usage and limit visibility | **Done** | Show reported token usage, context consumption, and reset times, distinguishing provider data from estimates. | The chat header shows a context meter (last-turn input vs reported context window) with a popover of last-turn and total tokens (input, cached, output), labelled as reported by the agent. Without a context window it shows counts only; without usage it shows nothing. Live runs use streamed usage. No values are estimated. **Limits:** no agent reports reset times or rate limits in this data, so none are shown; live agy runs report no usage; not verified in a browser. |
| 18 | Handoff bundle | **Done** | Produce a reviewable summary of the goal, decisions, changed files, test results, and remaining work for continuing with another agent. | A Handoff button (chat header) and palette action open an editable Markdown bundle: goal and follow-ups, latest agent summary, changed files, latest test run (from the transcript), context (agent, model, cwd, branch/worktree, session ID, resume command), and placeholders for decisions and remaining work. Missing evidence is stated explicitly. Actions: copy, download `.md`, or prefill a new session draft for a chosen agent (never auto-sent). No LLM summary; assembled from evidence. **Limits:** no diffstat; not verified in a browser. |

## Dependencies and Order

All tasks are done. They shipped in dependency order: E and 19 first, then 3,
11, 17, 8, 6, 15, 9, 18, 12, 16, 14, and 13 last.

Task **E** (agent event normalization) was a prerequisite, not one of the
features. It is **done**: sessions and runs now carry optional `usage`,
`current_tool`, and `pending` fields (see `Activity` in `server/src/model.rs`).
**Gap:** `pending` reports only Claude `AskUserQuestion` (question) and
`ExitPlanMode` (approval). Claude permission prompts, Codex approvals, and agy
approvals are not saved in transcripts, so they are not reported. Live agy runs
report no usage.

## Important Boundaries

- Drafts, reading position, tool expansion, archives, custom names, tags, collapsed project sections,
  and review markers are browser-local, not synchronized across devices.
- Pins and existing display/theme preferences are stored on the server.
- Run history (metadata only, last 500 runs) and pending queues are saved in the
  server's config directory (`runs.json`, `queues.json`). Event streams are not
  saved; transcripts hold them.
- A run that was running when the server stopped shows as Failed. Restored queues
  are paused. **A restart never starts or replays a prompt**; resume queues explicitly.
- Live control and queueing apply to runs started by Switchboard, not independent
  agents running in another terminal.
- Repository grouping reads metadata. Worktrees are created only on explicit
  request and are never deleted by the server. Concurrency warnings do not block runs.
- Push notifications need a secure origin (HTTPS or localhost) and cover only runs
  started by Switchboard.

## Implementation Map

| Area | Main implementation |
| --- | --- |
| Drafts and reading state | `web/src/lib/drafts.ts`, `web/src/lib/reading.ts`, `web/src/lib/chat-memory.svelte.ts`, `web/src/routes/chat/chat.svelte` |
| Unread and transcript search | `web/src/lib/transcript-search.ts`, `web/src/routes/chat/chat.svelte`, `web/src/routes/session-list.svelte` |
| Project grouping and ordering | `server/src/projects.rs`, `web/src/lib/projects.ts`, `web/src/lib/sessions.ts`, `web/src/routes/session-list.svelte` |
| Palette, archives, names, and tags | `web/src/lib/components/session-switcher.svelte`, `web/src/lib/session-actions.ts`, `web/src/lib/session-actions.svelte.ts` |
| Attention | `web/src/lib/attention.ts`, `web/src/lib/components/attention-list.svelte`, `web/src/lib/directory.svelte.ts`, `web/src/lib/components/attention-bell.svelte`, `web/src/routes/+page.svelte` |
| Model/effort display | `server/src/parse/inference.rs`, `web/src/lib/components/model-label.svelte` |
| Agent activity (usage, current tool, pending) | `server/src/model.rs` (`Activity`), `server/src/parse/*.rs`, `server/src/sessions.rs`, `server/src/runs.rs` |
| Session previews | `web/src/lib/preview.ts`, `web/src/lib/clock.svelte.ts`, `web/src/lib/components/session-label.svelte`, `server/src/parse/mod.rs` (`last_answer`) |
| Usage display | `web/src/lib/usage.ts`, `web/src/lib/components/usage-indicator.svelte` |
| Changed files | `server/src/changes.rs`, `web/src/lib/changes.ts`, `web/src/lib/components/files-panel.svelte` |
| Worktree launch | `server/src/worktrees.rs`, `web/src/lib/worktrees.ts`, `web/src/lib/components/checkout-notice.svelte`, `web/src/routes/new/+page.svelte` |
| Effort and presets | `server/src/runs.rs` (`validate_effort`), `server/src/config.rs` (`Preset`), `web/src/lib/presets.ts`, `web/src/lib/components/preset-picker.svelte` |
| Handoff | `web/src/lib/handoff.ts`, `web/src/lib/components/handoff-dialog.svelte` |
| Terminal and editor launch | `server/src/terminal.rs`, `web/src/lib/open-in.ts`, `web/src/routes/settings/+page.svelte` |
| Compare view | `web/src/routes/compare/+page.svelte`, `web/src/routes/chat/chat.svelte` (`label`, `active`, `hidden` props), `web/src/lib/session-actions.ts` (`compareHref`) |
| Model switching | `server/src/runs.rs` (`validate_model`, `command_with`), `server/src/config.rs` (`models`), `web/src/lib/drafts.ts`, `web/src/lib/components/composer.svelte` |
| Run history persistence | `server/src/runs.rs` (`Record`, `Runs::open`), `server/src/queue.rs` (`Queues::open`) |
| Notifications | `server/src/push.rs`, `web/src/lib/notifications.ts`, `web/src/lib/notifications.svelte.ts`, `web/src/service-worker.ts` |
| Message queue | `server/src/queue.rs`, `server/src/queue/tests.rs`, `web/src/lib/queues.svelte.ts`, `web/src/lib/components/message-queue.svelte`, `web/src/lib/components/composer.svelte` |

Update a task's status only when its requested workflow is implemented. Keep
remaining work explicit when only a subset is complete.
