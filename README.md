# agent-switchboard

Control your coding agents from your phone.
agent-switchboard is a web app (PWA) for Claude Code, Codex and agy.

- **Find sessions.** See all saved sessions of the three agents in one list. Search the full text of all sessions.
- **Read sessions.** The app shows text, reasoning and tool calls as separate blocks. It does not show the terminal UI.
- **Continue sessions.** Send a prompt to a saved session, or start a new session in a directory.
- **Live view.** A chat shows new messages immediately and stays at the newest message. This also applies when the agent runs in a terminal.
- **Stop a run.** Stop the agent while it works.

## Overview

Pin sessions from the session list to keep them at the top. Pins are stored on the server.
**Needs attention** shows new completions and failures. Open the chat or use the check mark to clear an item on this browser.
Completions you see in an open chat are marked reviewed automatically.
The bell on each screen links to this list and shows the number of outstanding sessions.
The app also updates its installed icon badge where supported while the app is visible.

Session rows and chat show the latest model and reasoning effort reported by the agent.
Open a chat to see the full model identifier. If the agent omits a setting, the app does not
guess it from the permission mode or the agent's current defaults.

Filter by agent or status, or choose **Pinned**. The status comes from the latest run known to this server:
**Live**, **Done**, **Failed** or **Stopped**. **Idle** means no run is known, including after a server restart.
It does not detect processes running in a separate terminal.

Press `Cmd+K` (`Ctrl+K` on Windows or Linux) anywhere after signing in to switch sessions.
Search by title, agent, directory, model or effort, use the arrow keys and Enter to open a session, or Escape to cancel.
For full-text search, use the search field on the overview.

## How it works

The server is one Rust binary. The frontend is a static Svelte app that the server sends to the browser.

- The server reads the session files of each agent. It does not change them.
- For each prompt, the server starts the agent in headless mode: `claude -p`, `codex exec` or `agy -p`.
- The agent prints JSON events. The server converts them to one common format and sends them to the browser as server-sent events.
- The server keeps the events of each run in memory. Thus the browser can connect again and miss nothing.

| Agent | Sessions on disk | Headless command |
|---|---|---|
| Claude Code | `~/.claude/projects/` | `claude -p --output-format stream-json` |
| Codex | `~/.codex/sessions/` | `codex exec --json` |
| agy | `~/.gemini/antigravity-cli/brain/` | `agy -p --output-format stream-json` |

## Search

Type in the search box to search the content of all sessions: prompts, answers, reasoning and tool inputs.
The search follows the rules of [mnemoloom](https://github.com/aamirsahmad/mnemoloom), with two additions for typing on a phone.

- Each word can match. Sessions that match more words rank higher.
- Put words in quotes to search for an exact phrase: `"rate limit"`.
- The full query as one phrase gets a boost. A match in the title gets a boost.
- Newer sessions rank higher.
- The last word matches as a prefix while you type: `kube` finds `kubernetes`.
- A word of five or more characters also matches with one typing error: `kubernetas` finds `kubernetes`.
- There is no query syntax. Characters such as `:`, `-` and `*` are plain text.

The server keeps a [tantivy](https://github.com/quickwit-oss/tantivy) index in `~/.cache/agent-switchboard/search-index`.
An indexer thread in the server updates the index when the server starts, and then each 20 seconds.
It reads only the sessions that changed. There is no separate daemon to install or to start.
The first pass takes some seconds. You can delete the index directory; the server makes it again.
The server uses only an empty directory or a directory that it made for the index.

## Requirements

- macOS or Linux.
- Rust 1.90 or later.
- Node.js 22 and pnpm, to build the frontend.
- One or more of `claude`, `codex` and `agy` on your `PATH`.

## Build and run

```bash
cd web && pnpm install && pnpm run build && cd ..
cargo run --release --manifest-path server/Cargo.toml -- --web web/build
```

The server prints its address and the access token.
Open `http://127.0.0.1:7433` and enter the token.

Options:

| Option | Default | Purpose |
|---|---|---|
| `--bind` | `127.0.0.1` | Address to listen on. |
| `--port` | `7433` | Port to listen on. |
| `--web` | `web/build` | Directory with the built frontend. |
| `--index` | `~/.cache/agent-switchboard/search-index` | Directory of the search index. You can also set `SWITCHBOARD_INDEX_DIR`. |
| `--config` | `~/.config/agent-switchboard/config.json` | File where user preferences (theme and chat display toggles) are saved. You can also set `SWITCHBOARD_CONFIG`. |
| `--token` | saved token | Access token. You can also set `SWITCHBOARD_TOKEN`. |

If you do not set a token, the server makes one on the first start.
The server saves it in `~/.config/agent-switchboard/token`.

## Use it on your phone

The server listens on `127.0.0.1` only. Do not open it to the internet.
A person who has the token can run commands on your computer.

Use a private network, for example Tailscale:

```bash
tailscale serve --bg 7433
```

Open the HTTPS address that Tailscale shows on your phone.
Then add the app to the home screen. Browsers install a PWA only from HTTPS or from `localhost`.

## Permission modes

Each prompt has a permission mode. A headless agent cannot ask you for approval, so the mode sets what the agent can do.

| Mode | Claude Code | Codex | agy |
|---|---|---|---|
| Read only | `--permission-mode plan` | `sandbox_mode="read-only"` | `--mode plan` |
| Edit files | `--permission-mode acceptEdits` | `sandbox_mode="workspace-write"` | `--mode accept-edits` |
| Full access | `--permission-mode bypassPermissions` | `--dangerously-bypass-approvals-and-sandbox` | `--dangerously-skip-permissions` |

## Development

```bash
cargo run --manifest-path server/Cargo.toml    # API on port 7433
cd web && pnpm run dev                         # frontend with hot reload; /api goes to port 7433
```

Checks:

```bash
cargo test --manifest-path server/Cargo.toml
cargo clippy --manifest-path server/Cargo.toml --all-targets
cd web && pnpm run check && pnpm test
```

Environment variables:

| Variable | Purpose |
|---|---|
| `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `AGY_HOME` | Home directory of each agent. |
| `SWITCHBOARD_CLAUDE_BIN`, `SWITCHBOARD_CODEX_BIN`, `SWITCHBOARD_AGY_BIN` | Program to start for each agent. |

## API

All paths start with `/api`. Each call needs the token, as the `sb_token` cookie or as `Authorization: Bearer <token>`.
The server refuses a cookie call that changes data if the call comes from another origin.

| Call | Purpose |
|---|---|
| `POST /login` | Body `{token}`. Sets the cookie. |
| `GET /config` | Get saved user preferences (`theme`, `show_thoughts`, `show_tools`, `group_tools`, `pinned_sessions`). |
| `POST /config`, `PUT /config` | Update user preferences (partial JSON body) and persist them on disk. To change one pin, send `{"pin":{"key":"codex:session_id","pinned":true}}`. |
| `GET /dirs?q=` | List matching server directories for path autocomplete (supports `~` expansion). |
| `GET /sessions` | List all sessions, newest first, with optional `model` and `effort` fields. |
| `GET /search?q=&agent=` | Search all sessions, or the sessions of one agent. Returns the best sessions first, each with a snippet. |
| `GET /sessions/{agent}/{id}/events` | Changes of one session file as server-sent events. Each message is `{from, events}`. |
| `GET /sessions/{agent}/{id}` | Get one session and its events. |
| `GET /runs` | List the runs of this server process, including `model` and `effort` when reported by the live agent. |
| `POST /runs` | Start a run. Body `{agent, prompt, mode, session_id?, cwd?}`. |
| `GET /runs/{id}/events` | Server-sent events of a run. |
| `POST /runs/{id}/stop` | Stop a run. |

## Limits

- The server keeps runs in memory. After a restart, the server does not know the runs that were in progress.
- The app controls only the runs that it started. It does not attach to an agent that runs in a terminal. You can read that session after the agent saves it.
- A search result opens the session at its end, not at the text that matches.
