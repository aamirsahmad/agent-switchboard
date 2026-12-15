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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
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

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// The agent reported its own session ID.
    Session { session_id: String },
    /// Metadata for the current run, not a transcript block.
    Model(ModelInfo),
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
