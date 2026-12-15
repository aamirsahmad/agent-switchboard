//! Normalized events. Each agent parser converts its own format to these.
//! The frontend reduces a list of events to a list of blocks.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Agent {
    Claude,
    Codex,
    Agy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    User,
    Text,
    Reasoning,
    Tool,
    Notice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolState {
    Running,
    Done,
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tool {
    pub name: String,
    pub input: Value,
    pub output: Option<String>,
    pub state: ToolState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Running,
    Done,
    Error,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ModelInfo {
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

/// Token counts that an agent reported. `None` means that the agent did not
/// report the value. Values are never estimated.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    /// All input tokens, cached tokens included.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<u64>,
    /// The part of `input` that the provider read from its cache.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<u64>,
}

/// Token usage that an agent reported. Each field is optional.
///
/// - Claude Code: `last` from each assistant message. A live run also gets
///   `total` and `context_window` from its final `result`.
/// - Codex: `last`, `total`, and `context_window` from `token_count` in
///   saved sessions. A live `codex exec` run gets `total` only.
/// - agy: `last` from each saved planner step. Live runs report nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// The latest model call. `input` is the context that the call used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<Tokens>,
    /// Totals for the run or session, as the agent counts them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<Tokens>,
    /// Size of the context window of the model, in tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
}

/// A tool call that has no result yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ToolCall {
    /// The ID of the tool block.
    pub id: String,
    pub name: String,
    /// One line from the input, for example the command or the question.
    pub summary: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PendingKind {
    /// The agent asked the user a question (Claude `AskUserQuestion`).
    Question,
    /// The agent asked the user to approve a plan (Claude `ExitPlanMode`).
    Approval,
}

/// The agent waits for the user. Only states that the agent reports with a
/// tool call are used. Codex and agy do not save approval prompts in their
/// session files, and headless runs cannot ask, so they never have one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Pending {
    pub kind: PendingKind,
    #[serde(flatten)]
    pub tool: ToolCall,
}

/// What a session or run does now, from its events. API responses flatten
/// this into the session or run object; each field is absent when unknown.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Activity {
    /// The latest usage that the agent reported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    /// The newest tool call that has no result.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_tool: Option<ToolCall>,
    /// The newest open question or approval request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending: Option<Pending>,
    /// Tool calls without a result, oldest first.
    #[serde(skip)]
    open: Vec<(ToolCall, Option<PendingKind>)>,
}

impl Activity {
    pub fn from_events<'a>(events: impl IntoIterator<Item = &'a Event>) -> Activity {
        let mut a = Activity::default();
        for e in events {
            a.apply(e);
        }
        a
    }

    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::Usage(u) => {
                let usage = self.usage.get_or_insert_default();
                if u.last.is_some() {
                    usage.last = u.last.clone();
                }
                if u.total.is_some() {
                    usage.total = u.total.clone();
                }
                usage.context_window = u.context_window.or(usage.context_window);
                return;
            }
            Event::Block {
                id, tool: Some(t), ..
            } => {
                self.open.retain(|(c, _)| c.id != *id);
                if t.state == ToolState::Running {
                    let kind = match t.name.as_str() {
                        "AskUserQuestion" => Some(PendingKind::Question),
                        "ExitPlanMode" => Some(PendingKind::Approval),
                        _ => None,
                    };
                    let call = ToolCall {
                        id: id.clone(),
                        name: t.name.clone(),
                        summary: summary(&t.input),
                    };
                    self.open.push((call, kind));
                }
            }
            Event::ToolResult { id, .. } => self.open.retain(|(c, _)| c.id != *id),
            // The run ended, so no tool runs and nothing waits.
            Event::Status { state, .. } if *state != RunState::Running => self.open.clear(),
            _ => return,
        }
        self.current_tool = self.open.last().map(|(c, _)| c.clone());
        self.pending = self.open.iter().rev().find_map(|(c, kind)| {
            Some(Pending {
                kind: (*kind)?,
                tool: c.clone(),
            })
        });
    }
}

const MAX_SUMMARY: usize = 120;

/// Get one short line from a tool input.
fn summary(input: &Value) -> String {
    let keys = [
        "command",
        "cmd",
        "CommandLine",
        "file_path",
        "path",
        "pattern",
        "query",
        "url",
        "description",
        "prompt",
        "plan",
    ];
    let text = input["questions"][0]["question"]
        .as_str()
        .or_else(|| keys.iter().find_map(|k| input[*k].as_str()))
        .map(str::to_string)
        // Older Codex shell commands are a list of arguments.
        .or_else(|| {
            let parts = input["command"]
                .as_array()?
                .iter()
                .filter_map(Value::as_str);
            Some(parts.collect::<Vec<_>>().join(" "))
        })
        .or_else(|| {
            input
                .as_object()?
                .values()
                .find_map(Value::as_str)
                .map(str::to_string)
        })
        .or_else(|| input.as_str().map(str::to_string))
        .unwrap_or_default();
    let line = text.trim().lines().next().unwrap_or("").trim();
    let mut out: String = line.chars().take(MAX_SUMMARY).collect();
    if out.len() < line.len() {
        out.push('…');
    }
    out
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// The agent reported its own session ID.
    Session { session_id: String },
    /// Metadata for the current run, not a transcript block.
    Model(ModelInfo),
    /// Token usage that the agent reported. Metadata, not a transcript block;
    /// `parse::transcript` does not return it.
    Usage(Usage),
    /// Create or replace the block with this ID.
    Block {
        id: String,
        kind: Kind,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        tool: Option<Tool>,
        streaming: bool,
    },
    /// Append text to a block. Creates the block if it does not exist.
    Delta {
        id: String,
        kind: Kind,
        text: String,
    },
    /// Set the result of a tool block.
    ToolResult {
        id: String,
        output: String,
        error: bool,
    },
    /// The run changed state. Not used in transcripts.
    Status {
        state: RunState,
        detail: Option<String>,
    },
}

/// Maximum length of a tool output that is sent to the client.
const MAX_OUTPUT: usize = 8000;

pub fn clip(s: &str) -> String {
    if s.len() <= MAX_OUTPUT {
        return s.to_string();
    }
    let mut end = MAX_OUTPUT;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n… [{} more bytes]", &s[..end], s.len() - end)
}

impl Event {
    pub fn block(
        id: impl Into<String>,
        kind: Kind,
        text: impl Into<String>,
        streaming: bool,
    ) -> Event {
        Event::Block {
            id: id.into(),
            kind,
            text: text.into(),
            tool: None,
            streaming,
        }
    }

    pub fn tool(
        id: impl Into<String>,
        name: impl Into<String>,
        input: Value,
        output: Option<&str>,
        state: ToolState,
    ) -> Event {
        Event::Block {
            id: id.into(),
            kind: Kind::Tool,
            text: String::new(),
            tool: Some(Tool {
                name: name.into(),
                input,
                output: output.map(clip),
                state,
            }),
            streaming: state == ToolState::Running,
        }
    }

    pub fn result(id: impl Into<String>, output: &str, error: bool) -> Event {
        Event::ToolResult {
            id: id.into(),
            output: clip(output),
            error,
        }
    }
}

/// Convert message content (a string, or a list of typed parts) to text.
pub fn flatten(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| match p {
                Value::String(s) => Some(s.clone()),
                _ => p.get("text").and_then(Value::as_str).map(str::to_string),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Mark each tool that has no result as done. Use this for transcripts only:
/// a saved session has no running tools.
pub fn close_tools(events: &mut [Event]) {
    for e in events {
        if let Event::Block {
            tool: Some(t),
            streaming,
            ..
        } = e
        {
            if t.state == ToolState::Running {
                t.state = ToolState::Done;
            }
            *streaming = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tokens(input: u64, cached: u64, output: u64) -> Tokens {
        Tokens {
            input: Some(input),
            cached: Some(cached),
            output: Some(output),
        }
    }

    #[test]
    fn activity_tracks_open_tools_and_questions() {
        let ask = json!({"questions":[{"question":"Which branch?\nMore.","options":[]}]});
        let mut a = Activity::from_events(&[
            Event::tool(
                "t1",
                "Bash",
                json!({"command":"ls -la"}),
                None,
                ToolState::Running,
            ),
            Event::tool("t2", "AskUserQuestion", ask, None, ToolState::Running),
        ]);
        let question = ToolCall {
            id: "t2".into(),
            name: "AskUserQuestion".into(),
            summary: "Which branch?".into(),
        };
        assert_eq!(a.current_tool, Some(question.clone()));
        assert_eq!(
            a.pending,
            Some(Pending {
                kind: PendingKind::Question,
                tool: question
            })
        );
        a.apply(&Event::result("t2", "main", false));
        assert_eq!(a.pending, None);
        assert_eq!(a.current_tool.as_ref().unwrap().summary, "ls -la");
        a.apply(&Event::Status {
            state: RunState::Done,
            detail: None,
        });
        assert_eq!(a.current_tool, None);
    }

    #[test]
    fn activity_finished_block_closes_tool() {
        let a = Activity::from_events(&[
            Event::tool(
                "c1",
                "shell",
                json!({"command":"echo"}),
                None,
                ToolState::Running,
            ),
            Event::tool(
                "c1",
                "shell",
                json!({"command":"echo"}),
                Some("x"),
                ToolState::Done,
            ),
        ]);
        assert_eq!(a.current_tool, None);
    }

    #[test]
    fn activity_merges_usage_reports() {
        let a = Activity::from_events(&[
            Event::Usage(Usage {
                last: Some(tokens(10, 4, 2)),
                ..Default::default()
            }),
            Event::Usage(Usage {
                total: Some(tokens(30, 8, 6)),
                context_window: Some(200_000),
                ..Default::default()
            }),
        ]);
        let usage = a.usage.unwrap();
        assert_eq!(usage.last, Some(tokens(10, 4, 2)));
        assert_eq!(usage.total, Some(tokens(30, 8, 6)));
        assert_eq!(usage.context_window, Some(200_000));
    }

    #[test]
    fn activity_serializes_flat_and_omits_unknowns() {
        assert_eq!(json!(Activity::default()), json!({}));
        let a = Activity::from_events(&[Event::tool(
            "p",
            "ExitPlanMode",
            json!({"plan":"# Plan\nsteps"}),
            None,
            ToolState::Running,
        )]);
        assert_eq!(
            json!(a)["pending"],
            json!({"kind":"approval","id":"p","name":"ExitPlanMode","summary":"# Plan"})
        );
    }

    #[test]
    fn summary_picks_a_short_line() {
        assert_eq!(
            summary(&json!({"command":["bash","-lc","ls"]})),
            "bash -lc ls"
        );
        assert_eq!(summary(&json!({"x":1,"other":"text"})), "text");
        assert_eq!(summary(&Value::Null), "");
        assert_eq!(
            summary(&json!({"cmd":"a".repeat(200)})).chars().count(),
            121
        );
    }
}
