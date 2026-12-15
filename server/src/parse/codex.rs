//! Codex: `codex exec --json` output and saved rollout files.

use serde_json::{Value, json};

use crate::model::{Event, Kind, Tokens, ToolState, Usage, flatten};

/// Parser for `codex exec --json`. Item IDs start again at `item_0` in each
/// run, so `prefix` makes them unique.
pub struct Live {
    pub prefix: String,
    /// Number of error notices so far. Makes their IDs unique.
    pub errors: usize,
}

impl Live {
    pub fn feed(&mut self, v: &Value) -> Vec<Event> {
        let kind = v["type"].as_str().unwrap_or("");
        match kind {
            "thread.started" => v["thread_id"]
                .as_str()
                .map(|s| {
                    vec![Event::Session {
                        session_id: s.to_string(),
                    }]
                })
                .unwrap_or_default(),
            "item.started" | "item.updated" | "item.completed" => self
                .item(&v["item"], kind != "item.completed")
                .into_iter()
                .collect(),
            // `codex exec` reports the totals of the thread.
            "turn.completed" => tokens(&v["usage"])
                .map(|total| {
                    Event::Usage(Usage {
                        total: Some(total),
                        ..Default::default()
                    })
                })
                .into_iter()
                .collect(),
            "turn.failed" | "error" => {
                let msg = v["error"]["message"].as_str().or(v["message"].as_str());
                self.errors += 1;
                let id = format!("{}error{}", self.prefix, self.errors);
                vec![Event::block(
                    id,
                    Kind::Notice,
                    msg.unwrap_or("The turn failed."),
                    false,
                )]
            }
            _ => Vec::new(),
        }
    }

    fn item(&self, item: &Value, open: bool) -> Option<Event> {
        let id = format!("{}{}", self.prefix, item["id"].as_str()?);
        let text = item["text"].as_str().unwrap_or("");
        let state = match item["status"].as_str() {
            Some("failed" | "declined") => ToolState::Error,
            _ if open => ToolState::Running,
            _ => ToolState::Done,
        };
        Some(match item["type"].as_str()? {
            "agent_message" => Event::block(id, Kind::Text, text, open),
            "reasoning" => Event::block(id, Kind::Reasoning, text, open),
            "error" => Event::block(
                id,
                Kind::Notice,
                item["message"].as_str().unwrap_or(""),
                false,
            ),
            "command_execution" => Event::tool(
                id,
                "shell",
                json!({ "command": item["command"] }),
                item["aggregated_output"].as_str().filter(|s| !s.is_empty()),
                state,
            ),
            "file_change" => Event::tool(
                id,
                "apply_patch",
                json!({ "changes": item["changes"] }),
                None,
                state,
            ),
            "mcp_tool_call" => {
                let name = format!(
                    "{}.{}",
                    item["server"].as_str().unwrap_or("mcp"),
                    item["tool"].as_str().unwrap_or("tool")
                );
                let output = [&item["result"], &item["error"]]
                    .into_iter()
                    .find(|v| !v.is_null())
                    .map(|v| v.to_string());
                Event::tool(
                    id,
                    name,
                    item["arguments"].clone(),
                    output.as_deref(),
                    state,
                )
            }
            "web_search" => Event::tool(
                id,
                "web_search",
                json!({ "query": item["query"] }),
                None,
                state,
            ),
            other => Event::tool(id, other, item.clone(), None, state),
        })
    }
}

/// Parser for a saved rollout file. Feed each line in order.
#[derive(Default)]
pub struct Transcript {
    /// True when the file has `UserMessage` items. Then the older
    /// `user_message` events are duplicates.
    pub has_user_items: bool,
    pub n: usize,
}

impl Transcript {
    pub fn line(&mut self, v: &Value) -> Vec<Event> {
        self.n += 1;
        let p = &v["payload"];
        let id = |key: &str| {
            p[key]
                .as_str()
                .map(str::to_string)
                .unwrap_or(format!("c{}", self.n))
        };
        let event = match (
            v["type"].as_str().unwrap_or(""),
            p["type"].as_str().unwrap_or(""),
        ) {
            ("event_msg", "item_completed") if p["item"]["type"] == "UserMessage" => {
                user(format!("c{}", self.n), &flatten(&p["item"]["content"]))
            }
            ("event_msg", "user_message") if !self.has_user_items => {
                user(format!("c{}", self.n), p["message"].as_str().unwrap_or(""))
            }
            ("response_item", "message") if p["role"] == "assistant" => Some(Event::block(
                id("id"),
                Kind::Text,
                flatten(&p["content"]),
                false,
            )),
            ("response_item", "reasoning") => {
                let text = flatten(&p["summary"]);
                (!text.trim().is_empty())
                    .then(|| Event::block(id("id"), Kind::Reasoning, text, false))
            }
            ("response_item", "function_call") => {
                let raw = p["arguments"].as_str().unwrap_or("");
                let input = serde_json::from_str(raw).unwrap_or(Value::String(raw.to_string()));
                let name = p["name"].as_str().unwrap_or("tool");
                Some(Event::tool(
                    id("call_id"),
                    name,
                    input,
                    None,
                    ToolState::Running,
                ))
            }
            ("response_item", "custom_tool_call") => {
                let name = p["name"].as_str().unwrap_or("tool");
                Some(Event::tool(
                    id("call_id"),
                    name,
                    p["input"].clone(),
                    None,
                    ToolState::Running,
                ))
            }
            ("response_item", "function_call_output" | "custom_tool_call_output") => {
                Some(Event::result(id("call_id"), &flatten(&p["output"]), false))
            }
            ("event_msg", "token_count") if p["info"].is_object() => {
                let info = &p["info"];
                Some(Event::Usage(Usage {
                    last: tokens(&info["last_token_usage"]),
                    total: tokens(&info["total_token_usage"]),
                    context_window: info["model_context_window"].as_u64(),
                }))
            }
            _ => None,
        };
        event.into_iter().collect()
    }
}

/// Codex counts cached tokens as part of `input_tokens`.
fn tokens(u: &Value) -> Option<Tokens> {
    Some(Tokens {
        input: Some(u["input_tokens"].as_u64()?),
        cached: u["cached_input_tokens"].as_u64(),
        output: u["output_tokens"].as_u64(),
    })
}

fn user(id: String, text: &str) -> Option<Event> {
    (!text.trim().is_empty()).then(|| Event::block(id, Kind::User, text, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_command_and_message() {
        let mut p = Live {
            prefix: "r1:".into(),
            errors: 0,
        };
        let started = json!({"type":"item.started","item":{"id":"item_0","type":"command_execution","command":"echo hi","aggregated_output":"","status":"in_progress"}});
        let done = json!({"type":"item.completed","item":{"id":"item_0","type":"command_execution","command":"echo hi","aggregated_output":"hi\n","exit_code":0,"status":"completed"}});
        let msg = json!({"type":"item.completed","item":{"id":"item_1","type":"agent_message","text":"Done."}});
        assert_eq!(
            p.feed(&started),
            vec![Event::tool(
                "r1:item_0",
                "shell",
                json!({"command":"echo hi"}),
                None,
                ToolState::Running
            )]
        );
        assert_eq!(
            p.feed(&done),
            vec![Event::tool(
                "r1:item_0",
                "shell",
                json!({"command":"echo hi"}),
                Some("hi\n"),
                ToolState::Done
            )]
        );
        assert_eq!(
            p.feed(&msg),
            vec![Event::block("r1:item_1", Kind::Text, "Done.", false)]
        );
        let started = json!({"type":"thread.started","thread_id":"t"});
        assert_eq!(
            p.feed(&started),
            vec![Event::Session {
                session_id: "t".into()
            }]
        );
    }

    #[test]
    fn usage_from_live_and_saved_events() {
        let mut p = Live {
            prefix: "r1:".into(),
            errors: 0,
        };
        let done = json!({"type":"turn.completed","usage":{"input_tokens":50,"cached_input_tokens":20,"output_tokens":3}});
        let total = Tokens {
            input: Some(50),
            cached: Some(20),
            output: Some(3),
        };
        assert_eq!(
            p.feed(&done),
            vec![Event::Usage(Usage {
                total: Some(total.clone()),
                ..Default::default()
            })]
        );
        let mut t = Transcript::default();
        let count = json!({"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":50,"cached_input_tokens":20,"output_tokens":3},"last_token_usage":{"input_tokens":30,"cached_input_tokens":0,"output_tokens":1},"model_context_window":1000}}});
        assert_eq!(
            t.line(&count),
            vec![Event::Usage(Usage {
                last: Some(Tokens {
                    input: Some(30),
                    cached: Some(0),
                    output: Some(1)
                }),
                total: Some(total),
                context_window: Some(1000),
            })]
        );
        let empty = json!({"type":"event_msg","payload":{"type":"token_count","info":null}});
        assert!(t.line(&empty).is_empty());
    }

    #[test]
    fn transcript_call_and_output() {
        let mut t = Transcript::default();
        let call = json!({"type":"response_item","payload":{"type":"function_call","name":"exec","arguments":"{\"cmd\":\"ls\"}","call_id":"k1"}});
        let out = json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"k1","output":"a.txt"}});
        assert_eq!(
            t.line(&call),
            vec![Event::tool(
                "k1",
                "exec",
                json!({"cmd":"ls"}),
                None,
                ToolState::Running
            )]
        );
        assert_eq!(t.line(&out), vec![Event::result("k1", "a.txt", false)]);
    }
}
