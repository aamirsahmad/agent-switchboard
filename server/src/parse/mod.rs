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

use crate::model::{Agent, Event, close_tools};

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
    let mut events: Vec<Event> = match agent {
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
    };
    close_tools(&mut events);
    Ok(events)
}
