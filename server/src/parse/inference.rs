use serde_json::Value;

use crate::model::{Agent, ModelInfo};

fn field<'a>(v: &'a Value, paths: &[&str]) -> Option<&'a str> {
    paths.iter().find_map(|path| {
        v.pointer(path)?
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "<synthetic>")
    })
}

/// Read only agent-owned metadata records, never model names from prompts or tools.
pub fn model_info(agent: Agent, v: &Value) -> Option<ModelInfo> {
    let kind = v["type"].as_str().unwrap_or_default();
    let (mut model, mut effort) = match agent {
        Agent::Codex => {
            let context = match kind {
                "turn_context" | "session_meta" => &v["payload"],
                "thread.started" | "turn.started" => v,
                _ => return None,
            };
            (
                field(context, &["/model", "/collaboration_mode/settings/model"])?,
                field(
                    context,
                    &[
                        "/effort",
                        "/reasoning_effort",
                        "/model_reasoning_effort",
                        "/collaboration_mode/settings/reasoning_effort",
                    ],
                ),
            )
        }
        Agent::Claude => {
            if v["isSidechain"] == true || !v["parent_tool_use_id"].is_null() {
                return None;
            }
            let model = match kind {
                "assistant" => field(v, &["/message/model", "/requestedModel"])?,
                "system" if v["subtype"] == "init" => field(v, &["/model"])?,
                "stream_event" if v["event"]["type"] == "message_start" => {
                    field(v, &["/event/message/model"])?
                }
                _ => return None,
            };
            (
                model,
                field(
                    v,
                    &[
                        "/perTurnEffort",
                        "/effort",
                        "/effortLevel",
                        "/output_config/effort",
                    ],
                ),
            )
        }
        Agent::Agy => {
            let step = match v["event"].as_str() {
                Some("step_update") => &v["step_update"],
                Some("init") => v,
                _ if kind == "PLANNER_RESPONSE" => v,
                _ => return None,
            };
            (
                field(step, &["/model"])?,
                field(step, &["/effort", "/reasoning_effort", "/thinking_level"]),
            )
        }
    };
    // agy also records the thinking level as a model variant, e.g. gemini-…-high.
    if agent == Agent::Agy
        && let Some((base, level)) = model.rsplit_once('-')
        && !base.is_empty()
        && matches!(
            level,
            "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
        )
    {
        model = base;
        effort = effort.or(Some(level));
    }
    Some(ModelInfo {
        model: model.to_owned(),
        effort: effort.map(str::to_owned),
    })
}
