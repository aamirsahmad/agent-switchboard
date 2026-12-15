//! Claude Code: `stream-json` output and saved session files.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::model::{Event, Kind, Tokens, ToolState, Usage, flatten};

/// Get the prompt that the user typed. Returns `None` for text that Claude
/// Code wrote itself. A slash command becomes `/name args`.
pub fn prompt_text(text: &str) -> Option<String> {
    let t = text.trim();
    let tag = |name: &str| {
        let (_, rest) = t.split_once(&format!("<{name}>"))?;
        Some(rest.split_once(&format!("</{name}>"))?.0.trim())
    };
    if let Some(command) = tag("command-name") {
        return Some(
            format!("{command} {}", tag("command-args").unwrap_or(""))
                .trim()
                .to_string(),
        );
    }
    let noise = [
        "<local-command",
        "<system-reminder",
        "<task-notification",
        "<command-message",
    ];
    (!t.is_empty() && !noise.iter().any(|p| t.starts_with(p))).then(|| t.to_string())
}

struct Open {
    id: String,
    kind: Kind,
    text: String,
    name: String,
}

/// Parser for `claude -p --output-format stream-json --include-partial-messages`.
#[derive(Default)]
pub struct Live {
    /// Open content blocks, by (parent tool ID, block index).
    open: HashMap<(String, u64), Open>,
    /// Current message ID, by parent tool ID.
    current: HashMap<String, String>,
    /// Messages that arrived as stream events. Their final copy is ignored.
    streamed: HashSet<String>,
    /// Model of the latest main-thread message. Selects the context window.
    model: String,
}

impl Live {
    pub fn feed(&mut self, v: &Value) -> Vec<Event> {
        let parent = v["parent_tool_use_id"].as_str().unwrap_or("").to_string();
        match v["type"].as_str().unwrap_or("") {
            "system" if v["subtype"] == "init" => v["session_id"]
                .as_str()
                .map(|s| {
                    vec![Event::Session {
                        session_id: s.to_string(),
                    }]
                })
                .unwrap_or_default(),
            "stream_event" => self.stream(parent, &v["event"]),
            "assistant" => {
                let mut out = Vec::new();
                if parent.is_empty() {
                    if let Some(model) = v["message"]["model"].as_str() {
                        self.model = model.to_string();
                    }
                    out.extend(message_usage(&v["message"]));
                }
                let id = v["message"]["id"].as_str().unwrap_or("");
                if !self.streamed.contains(id) {
                    let base = v["uuid"].as_str().unwrap_or(id);
                    out.extend(assistant_blocks(base, &v["message"]["content"]));
                }
                out
            }
            "user" => tool_results(&v["message"]["content"]),
            "result" => {
                let mut out = Vec::new();
                let total = tokens(&v["usage"]);
                let context_window = v["modelUsage"][&self.model]["contextWindow"].as_u64();
                if total.is_some() || context_window.is_some() {
                    out.push(Event::Usage(Usage {
                        last: None,
                        total,
                        context_window,
                    }));
                }
                if v["is_error"] == true {
                    let text = v["result"].as_str().unwrap_or("The run failed.");
                    out.push(Event::block(
                        format!("result:{}", v["uuid"].as_str().unwrap_or("")),
                        Kind::Notice,
                        text,
                        false,
                    ));
                }
                out
            }
            _ => Vec::new(),
        }
    }

    fn stream(&mut self, parent: String, e: &Value) -> Vec<Event> {
        let index = e["index"].as_u64().unwrap_or(0);
        match e["type"].as_str().unwrap_or("") {
            "message_start" => {
                if let Some(id) = e["message"]["id"].as_str() {
                    self.streamed.insert(id.to_string());
                    self.current.insert(parent, id.to_string());
                }
                Vec::new()
            }
            "content_block_start" => {
                let b = &e["content_block"];
                let msg = self.current.get(&parent).cloned().unwrap_or_default();
                let (id, kind, name) = match b["type"].as_str().unwrap_or("") {
                    "text" => (format!("{msg}:{index}"), Kind::Text, String::new()),
                    "thinking" => (format!("{msg}:{index}"), Kind::Reasoning, String::new()),
                    "tool_use" => (
                        b["id"].as_str().unwrap_or("").to_string(),
                        Kind::Tool,
                        b["name"].as_str().unwrap_or("tool").to_string(),
                    ),
                    _ => return Vec::new(),
                };
                let event = match kind {
                    Kind::Tool => Event::tool(&id, &name, Value::Null, None, ToolState::Running),
                    _ => Event::block(&id, kind, "", true),
                };
                self.open.insert(
                    (parent, index),
                    Open {
                        id,
                        kind,
                        text: String::new(),
                        name,
                    },
                );
                vec![event]
            }
            "content_block_delta" => {
                let Some(open) = self.open.get_mut(&(parent, index)) else {
                    return Vec::new();
                };
                let d = &e["delta"];
                let piece = match d["type"].as_str().unwrap_or("") {
                    "text_delta" => d["text"].as_str(),
                    "thinking_delta" => d["thinking"].as_str(),
                    "input_json_delta" => d["partial_json"].as_str(),
                    _ => None,
                };
                let Some(piece) = piece.filter(|p| !p.is_empty()) else {
                    return Vec::new();
                };
                open.text.push_str(piece);
                if open.kind == Kind::Tool {
                    return Vec::new();
                }
                vec![Event::Delta {
                    id: open.id.clone(),
                    kind: open.kind,
                    text: piece.to_string(),
                }]
            }
            "content_block_stop" => {
                let Some(open) = self.open.remove(&(parent, index)) else {
                    return Vec::new();
                };
                vec![match open.kind {
                    Kind::Tool => {
                        let input = serde_json::from_str(&open.text).unwrap_or(Value::Null);
                        Event::tool(open.id, open.name, input, None, ToolState::Running)
                    }
                    kind => Event::block(open.id, kind, open.text, false),
                }]
            }
            _ => Vec::new(),
        }
    }
}

/// Claude counts cache reads and cache writes apart from `input_tokens`.
fn tokens(u: &Value) -> Option<Tokens> {
    let n = |key: &str| u[key].as_u64();
    let cached = n("cache_read_input_tokens");
    Some(Tokens {
        input: Some(
            n("input_tokens")?
                + cached.unwrap_or(0)
                + n("cache_creation_input_tokens").unwrap_or(0),
        ),
        cached,
        output: n("output_tokens"),
    })
}

/// Usage of the API call that made an assistant message.
fn message_usage(message: &Value) -> Option<Event> {
    if message["model"] == "<synthetic>" {
        return None;
    }
    Some(Event::Usage(Usage {
        last: Some(tokens(&message["usage"])?),
        ..Default::default()
    }))
}

fn assistant_blocks(base: &str, content: &Value) -> Vec<Event> {
    let mut out = Vec::new();
    for (i, b) in content.as_array().into_iter().flatten().enumerate() {
        let id = format!("{base}:{i}");
        match b["type"].as_str().unwrap_or("") {
            "text" => {
                let text = b["text"].as_str().unwrap_or("");
                if !text.trim().is_empty() {
                    out.push(Event::block(id, Kind::Text, text, false));
                }
            }
            "thinking" => {
                let text = b["thinking"].as_str().unwrap_or("");
                if !text.trim().is_empty() {
                    out.push(Event::block(id, Kind::Reasoning, text, false));
                }
            }
            "tool_use" => out.push(Event::tool(
                b["id"].as_str().unwrap_or(&id),
                b["name"].as_str().unwrap_or("tool"),
                b["input"].clone(),
                None,
                ToolState::Running,
            )),
            _ => {}
        }
    }
    out
}

fn tool_results(content: &Value) -> Vec<Event> {
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["type"] == "tool_result")
        .filter_map(|b| {
            let id = b["tool_use_id"].as_str()?;
            Some(Event::result(
                id,
                &flatten(&b["content"]),
                b["is_error"] == true,
            ))
        })
        .collect()
}

/// Convert one line of a saved session file.
pub fn transcript_line(v: &Value) -> Vec<Event> {
    if v["isSidechain"] == true {
        return Vec::new();
    }
    let uuid = v["uuid"].as_str().unwrap_or("");
    let content = &v["message"]["content"];
    match v["type"].as_str().unwrap_or("") {
        "assistant" => {
            let mut out: Vec<Event> = message_usage(&v["message"]).into_iter().collect();
            out.extend(assistant_blocks(uuid, content));
            out
        }
        "user" => {
            let mut out = tool_results(content);
            if v["isMeta"] != true {
                let text = match content {
                    Value::String(s) => s.clone(),
                    Value::Array(parts) => parts
                        .iter()
                        .filter(|p| p["type"] == "text")
                        .filter_map(|p| p["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("\n"),
                    _ => String::new(),
                };
                if let Some(text) = prompt_text(&text) {
                    out.push(Event::block(uuid, Kind::User, text, false));
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn feed_all(lines: &[Value]) -> Vec<Event> {
        let mut p = Live::default();
        lines.iter().flat_map(|l| p.feed(l)).collect()
    }

    #[test]
    fn streams_text_and_ignores_final_copy() {
        let ev = feed_all(&[
            json!({"type":"system","subtype":"init","session_id":"s1"}),
            json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"m1"}}}),
            json!({"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text"}}}),
            json!({"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hel"}}}),
            json!({"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"lo"}}}),
            json!({"type":"stream_event","event":{"type":"content_block_stop","index":0}}),
            json!({"type":"assistant","uuid":"u1","message":{"id":"m1","content":[{"type":"text","text":"Hello"}]}}),
        ]);
        assert_eq!(
            ev[0],
            Event::Session {
                session_id: "s1".into()
            }
        );
        assert_eq!(ev[1], Event::block("m1:0", Kind::Text, "", true));
        assert_eq!(
            ev[2],
            Event::Delta {
                id: "m1:0".into(),
                kind: Kind::Text,
                text: "Hel".into()
            }
        );
        assert_eq!(ev[4], Event::block("m1:0", Kind::Text, "Hello", false));
        assert_eq!(ev.len(), 5);
    }

    #[test]
    fn tool_call_gets_input_and_result() {
        let ev = feed_all(&[
            json!({"type":"stream_event","event":{"type":"message_start","message":{"id":"m1"}}}),
            json!({"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t1","name":"Bash"}}}),
            json!({"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"command\":"}}}),
            json!({"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"\"ls\"}"}}}),
            json!({"type":"stream_event","event":{"type":"content_block_stop","index":0}}),
            json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"a.txt","is_error":false}]}}),
        ]);
        assert_eq!(
            ev[1],
            Event::tool(
                "t1",
                "Bash",
                json!({"command":"ls"}),
                None,
                ToolState::Running
            )
        );
        assert_eq!(ev[2], Event::result("t1", "a.txt", false));
    }

    #[test]
    fn reports_usage_and_context_window() {
        let usage = json!({"input_tokens":2,"cache_creation_input_tokens":30,"cache_read_input_tokens":100,"output_tokens":7});
        let ev = feed_all(&[
            json!({"type":"assistant","parent_tool_use_id":null,"uuid":"u1","message":{"id":"m1","model":"claude-x","usage":usage,"content":[]}}),
            json!({"type":"assistant","parent_tool_use_id":"t9","uuid":"u2","message":{"id":"m2","model":"claude-sub","usage":usage,"content":[]}}),
            json!({"type":"result","is_error":false,"usage":{"input_tokens":5,"output_tokens":9},"modelUsage":{"claude-x":{"contextWindow":200000},"claude-sub":{"contextWindow":1}}}),
        ]);
        assert_eq!(
            ev,
            vec![
                Event::Usage(Usage {
                    last: Some(Tokens {
                        input: Some(132),
                        cached: Some(100),
                        output: Some(7)
                    }),
                    ..Default::default()
                }),
                Event::Usage(Usage {
                    last: None,
                    total: Some(Tokens {
                        input: Some(5),
                        cached: None,
                        output: Some(9)
                    }),
                    context_window: Some(200000)
                }),
            ]
        );
        let synthetic = json!({"type":"assistant","uuid":"s","message":{"model":"<synthetic>","usage":{"input_tokens":0},"content":[]}});
        assert!(transcript_line(&synthetic).is_empty());
    }

    #[test]
    fn transcript_skips_meta_and_noise() {
        let meta = json!({"type":"user","uuid":"a","isMeta":true,"message":{"content":"x"}});
        let noise =
            json!({"type":"user","uuid":"b","message":{"content":"<local-command-stdout>x"}});
        let real = json!({"type":"user","uuid":"c","message":{"content":"fix the bug"}});
        let slash = "<command-name>/goal</command-name>\n<command-args>ship it</command-args>";
        assert_eq!(prompt_text(slash).as_deref(), Some("/goal ship it"));
        assert!(transcript_line(&meta).is_empty());
        assert!(transcript_line(&noise).is_empty());
        assert_eq!(
            transcript_line(&real),
            vec![Event::block("c", Kind::User, "fix the bug", false)]
        );
    }
}
