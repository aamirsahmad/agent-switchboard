//! Antigravity CLI (`agy`): `stream-json` output and saved step transcripts.

use std::collections::{HashMap, VecDeque};

use serde_json::Value;

use crate::model::{Event, Kind, Tokens, ToolState, Usage};

/// Parser for `agy -p --output-format stream-json`.
pub struct Live {
    pub prefix: String,
    /// Response text so far, by step index.
    text: HashMap<u64, String>,
}

impl Live {
    pub fn new(prefix: String) -> Live {
        Live {
            prefix,
            text: HashMap::new(),
        }
    }

    pub fn feed(&mut self, v: &Value) -> Vec<Event> {
        match v["event"].as_str().unwrap_or("") {
            "init" => v["conversation_id"]
                .as_str()
                .map(|s| {
                    vec![Event::Session {
                        session_id: s.to_string(),
                    }]
                })
                .unwrap_or_default(),
            "step_update" => self.step(&v["step_update"]),
            "result" if v["result"]["status"] != "SUCCESS" => {
                let r = &v["result"];
                let text = r["error"]
                    .as_str()
                    .or(r["status"].as_str())
                    .unwrap_or("The run failed.");
                vec![Event::block(
                    format!("{}result", self.prefix),
                    Kind::Notice,
                    text,
                    false,
                )]
            }
            _ => Vec::new(),
        }
    }

    fn step(&mut self, s: &Value) -> Vec<Event> {
        let index = s["step_index"].as_u64().unwrap_or(0);
        let id = format!("{}{index}", self.prefix);
        let done = s["state"] == "DONE";
        match s["step_type"].as_str().unwrap_or("") {
            "agent_response" => {
                let mut out = Vec::new();
                let piece = s["text_delta"].as_str().unwrap_or("");
                if !piece.is_empty() {
                    self.text.entry(index).or_default().push_str(piece);
                    out.push(Event::Delta {
                        id: id.clone(),
                        kind: Kind::Text,
                        text: piece.to_string(),
                    });
                }
                if done && let Some(text) = self.text.remove(&index) {
                    out.push(Event::block(id, Kind::Text, text.trim_end(), false));
                }
                out
            }
            "tool" => {
                let info = &s["tool_info"];
                let name = info["name"]
                    .as_str()
                    .or(s["tool_name"].as_str())
                    .unwrap_or("tool");
                let state = if done {
                    ToolState::Done
                } else {
                    ToolState::Running
                };
                vec![Event::tool(
                    id,
                    name,
                    info["parameters"].clone(),
                    info["output"].as_str(),
                    state,
                )]
            }
            _ => Vec::new(),
        }
    }
}

/// Get the user text from a `USER_INPUT` step.
fn user_request(content: &str) -> &str {
    content
        .split_once("<USER_REQUEST>")
        .and_then(|(_, rest)| rest.split_once("</USER_REQUEST>"))
        .map_or(content, |(inner, _)| inner)
        .trim()
}

/// In saved transcripts each argument value is a JSON-encoded string.
fn decode_args(args: &Value) -> Value {
    let Some(map) = args.as_object() else {
        return args.clone();
    };
    map.iter()
        .map(|(k, v)| {
            let decoded = v
                .as_str()
                .and_then(|s| serde_json::from_str::<Value>(s).ok());
            (k.clone(), decoded.unwrap_or_else(|| v.clone()))
        })
        .collect::<serde_json::Map<_, _>>()
        .into()
}

/// Remove the timestamp lines that `agy` puts before a tool output.
fn tool_output(content: &str) -> &str {
    let mut rest = content;
    while rest.starts_with("Created At:") || rest.starts_with("Completed At:") {
        rest = rest.split_once('\n').map_or("", |(_, r)| r);
    }
    rest
}

/// Parser for a saved step transcript. Feed each line in order.
#[derive(Default)]
pub struct Transcript {
    /// Tool calls that do not have a result yet, oldest first.
    pending: VecDeque<String>,
}

impl Transcript {
    pub fn line(&mut self, v: &Value) -> Vec<Event> {
        let step = v["step_index"].as_u64().unwrap_or(0);
        let content = v["content"].as_str().unwrap_or("");
        match v["type"].as_str().unwrap_or("") {
            "USER_INPUT" => {
                // A tool call that was interrupted has no result. Forget it,
                // or each later result goes to the wrong call.
                self.pending.clear();
                vec![Event::block(
                    format!("a{step}"),
                    Kind::User,
                    user_request(content),
                    false,
                )]
            }
            "PLANNER_RESPONSE" => {
                let mut out = Vec::new();
                // agy counts cache reads apart from `input_tokens`.
                if let Some(input) = v["input_tokens"].as_u64() {
                    let cached = v["cache_read_tokens"].as_u64();
                    out.push(Event::Usage(Usage {
                        last: Some(Tokens {
                            input: Some(input + cached.unwrap_or(0)),
                            cached,
                            output: v["output_tokens"].as_u64(),
                        }),
                        ..Default::default()
                    }));
                }
                if let Some(t) = v["thinking"].as_str().filter(|t| !t.trim().is_empty()) {
                    out.push(Event::block(
                        format!("a{step}:think"),
                        Kind::Reasoning,
                        t,
                        false,
                    ));
                }
                if !content.trim().is_empty() {
                    out.push(Event::block(format!("a{step}"), Kind::Text, content, false));
                }
                for (i, call) in v["tool_calls"].as_array().into_iter().flatten().enumerate() {
                    let id = format!("a{step}:{i}");
                    let name = call["name"].as_str().unwrap_or("tool");
                    out.push(Event::tool(
                        &id,
                        name,
                        decode_args(&call["args"]),
                        None,
                        ToolState::Running,
                    ));
                    self.pending.push_back(id);
                }
                out
            }
            "SYSTEM_MESSAGE" => Vec::new(),
            // Each other model step is the result of the oldest open tool call.
            _ if v["source"] == "MODEL" => self
                .pending
                .pop_front()
                .map(|id| Event::result(id, tool_output(content), false))
                .into_iter()
                .collect(),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn live_text_and_tool() {
        let mut p = Live::new("r1:".into());
        let tool = json!({"event":"step_update","step_update":{"step_index":2,"state":"DONE","step_type":"tool","tool_name":"run_command","tool_info":{"name":"run_command","parameters":{"CommandLine":"echo hi"},"output":"hi"}}});
        assert_eq!(
            p.feed(&tool),
            vec![Event::tool(
                "r1:2",
                "run_command",
                json!({"CommandLine":"echo hi"}),
                Some("hi"),
                ToolState::Done
            )]
        );
        let a = json!({"event":"step_update","step_update":{"step_index":3,"state":"ACTIVE","step_type":"agent_response","text_delta":"Hi."}});
        let b = json!({"event":"step_update","step_update":{"step_index":3,"state":"DONE","step_type":"agent_response","text_delta":"\n"}});
        assert_eq!(
            p.feed(&a),
            vec![Event::Delta {
                id: "r1:3".into(),
                kind: Kind::Text,
                text: "Hi.".into()
            }]
        );
        assert_eq!(
            p.feed(&b)[1],
            Event::block("r1:3", Kind::Text, "Hi.", false)
        );
    }

    #[test]
    fn transcript_pairs_results_with_calls() {
        let mut t = Transcript::default();
        let user = json!({"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","content":"<USER_REQUEST>\ncommit\n</USER_REQUEST>\n<ADDITIONAL_METADATA>x</ADDITIONAL_METADATA>"});
        assert_eq!(
            t.line(&user),
            vec![Event::block("a0", Kind::User, "commit", false)]
        );
        let plan = json!({"step_index":1,"source":"MODEL","type":"PLANNER_RESPONSE","tool_calls":[{"name":"run_command","args":{"CommandLine":"\"git status\""}}]});
        assert_eq!(
            t.line(&plan),
            vec![Event::tool(
                "a1:0",
                "run_command",
                json!({"CommandLine":"git status"}),
                None,
                ToolState::Running
            )]
        );
        let usage = json!({"step_index":3,"source":"MODEL","type":"PLANNER_RESPONSE","content":"","input_tokens":30,"cache_read_tokens":70,"output_tokens":5});
        assert_eq!(
            t.line(&usage),
            vec![Event::Usage(Usage {
                last: Some(Tokens {
                    input: Some(100),
                    cached: Some(70),
                    output: Some(5)
                }),
                ..Default::default()
            })]
        );
        let result = json!({"step_index":2,"source":"MODEL","type":"GENERIC","content":"Created At: x\nCompleted At: y\nclean"});
        assert_eq!(t.line(&result), vec![Event::result("a1:0", "clean", false)]);
    }
}
