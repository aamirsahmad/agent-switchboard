//! Parsers that convert agent output to normalized events.

pub mod agy;
pub mod claude;
pub mod codex;
mod inference;

pub use inference::model_info;

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use serde_json::Value;

use crate::model::{Activity, Agent, Event, Kind, close_tools};

/// Parser for the live output of one run.
pub enum Live {
    Claude(claude::Live),
    Codex(codex::Live),
    Agy(agy::Live),
}

impl Live {
    /// `prefix` must be different for each run.
    pub fn new(agent: Agent, prefix: String) -> Live {
        match agent {
            Agent::Claude => Live::Claude(claude::Live::default()),
            Agent::Codex => Live::Codex(codex::Live { prefix, errors: 0 }),
            Agent::Agy => Live::Agy(agy::Live::new(prefix)),
        }
    }

    /// Feed one output line. Lines that are not JSON give no events.
    pub fn feed(&mut self, line: &[u8]) -> Vec<Event> {
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            return Vec::new();
        };
        let (agent, mut events) = match self {
            Live::Claude(p) => (Agent::Claude, p.feed(&v)),
            Live::Codex(p) => (Agent::Codex, p.feed(&v)),
            Live::Agy(p) => (Agent::Agy, p.feed(&v)),
        };
        if let Some(info) = model_info(agent, &v) {
            events.push(Event::Model(info));
        }
        events
    }
}

/// Read a saved session file and convert it to events.
pub fn transcript(agent: Agent, path: &Path) -> std::io::Result<Vec<Event>> {
    let lines = || -> std::io::Result<_> {
        // Split on bytes: a line that is not UTF-8 or not JSON is skipped.
        Ok(BufReader::new(File::open(path)?)
            .split(b'\n')
            .map_while(Result::ok)
            .filter_map(|l| serde_json::from_slice::<Value>(&l).ok()))
    };
    let mut events = saved_events(agent, lines)?;
    // Usage is metadata. Clients count transcript events, so leave it out.
    events.retain(|e| !matches!(e, Event::Usage(_)));
    close_tools(&mut events);
    Ok(events)
}

/// Get the activity and the last answer from lines at the end of a saved
/// session file. A tool result whose call is before the first line is ignored.
pub fn activity(agent: Agent, lines: &[Value]) -> (Activity, Option<String>) {
    let events = saved_events(agent, || Ok(lines.iter().cloned())).unwrap_or_default();
    (Activity::from_events(&events), last_answer(&events))
}

const MAX_ANSWER: usize = 200;

/// One short line from the newest assistant text, whitespace collapsed.
fn last_answer(events: &[Event]) -> Option<String> {
    let text = events.iter().rev().find_map(|e| match e {
        Event::Block {
            kind: Kind::Text,
            text,
            ..
        } if !text.trim().is_empty() => Some(text),
        _ => None,
    })?;
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = line.chars().take(MAX_ANSWER).collect();
    if out.len() < line.len() {
        out.push('…');
    }
    Some(out)
}

/// Convert the lines of a saved session file, including `Usage` events.
/// `lines` reads the lines again each time that it is called.
fn saved_events<I: Iterator<Item = Value>>(
    agent: Agent,
    lines: impl Fn() -> std::io::Result<I>,
) -> std::io::Result<Vec<Event>> {
    Ok(match agent {
        Agent::Claude => lines()?.flat_map(|v| claude::transcript_line(&v)).collect(),
        Agent::Codex => {
            let has_user_items = lines()?.any(|v| v["payload"]["item"]["type"] == "UserMessage");
            let mut p = codex::Transcript {
                has_user_items,
                ..Default::default()
            };
            lines()?.flat_map(|v| p.line(&v)).collect()
        }
        Agent::Agy => {
            let mut p = agy::Transcript::default();
            lines()?.flat_map(|v| p.line(&v)).collect()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PendingKind;
    use serde_json::json;

    #[test]
    fn transcript_leaves_out_usage_and_activity_keeps_it() {
        let lines = [
            json!({"type":"assistant","uuid":"a","message":{"model":"m","usage":{"input_tokens":1,"output_tokens":2},"content":[{"type":"tool_use","id":"t1","name":"AskUserQuestion","input":{"questions":[{"question":"Ship it?"}]}}]}}),
        ];
        let path =
            std::env::temp_dir().join(format!("switchboard-usage-{}.jsonl", std::process::id()));
        std::fs::write(&path, format!("{}\n", lines[0])).unwrap();
        let events = transcript(Agent::Claude, &path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(events.len(), 1);
        assert!(!events.iter().any(|e| matches!(e, Event::Usage(_))));

        let (a, _) = activity(Agent::Claude, &lines);
        assert_eq!(a.usage.unwrap().last.unwrap().output, Some(2));
        let pending = a.pending.unwrap();
        assert_eq!(pending.kind, PendingKind::Question);
        assert_eq!(pending.tool.summary, "Ship it?");
    }

    #[test]
    fn last_answer_is_the_newest_assistant_text_on_one_line() {
        let claude = [
            json!({"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"Old answer"}]}}),
            json!({"type":"assistant","message":{"id":"m2","content":[{"type":"text","text":"  Fixed the bug.\n\n  Tests   pass. "},{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls"}}]}}),
            json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]}}),
        ];
        assert_eq!(
            activity(Agent::Claude, &claude).1.as_deref(),
            Some("Fixed the bug. Tests pass.")
        );

        let long = "word ".repeat(100);
        let codex = [
            json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":long}]}}),
        ];
        let answer = activity(Agent::Codex, &codex).1.unwrap();
        assert_eq!(answer.chars().count(), MAX_ANSWER + 1);
        assert!(answer.ends_with('…'));

        let agy = [json!({"step_index":1,"type":"PLANNER_RESPONSE","content":"Pushed to main."})];
        assert_eq!(
            activity(Agent::Agy, &agy).1.as_deref(),
            Some("Pushed to main.")
        );

        let none = [json!({"type":"user","message":{"content":"hi"}})];
        assert_eq!(activity(Agent::Claude, &none).1, None);
    }
}
