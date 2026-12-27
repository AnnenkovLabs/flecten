use fl_base::json::stringify;
use fl_base::utf16;
use fl_proto_services::twin::TwinSourceId;
use serde_json::Value;

const MAX_STEPS: usize = 40;
const MAX_FIELD: usize = 400;
const MAX_WORK: usize = 4000;

fn clip(text: &str) -> String {
    if utf16::len(text) <= MAX_FIELD {
        text.to_owned()
    } else {
        format!("{}…", utf16::head(text, MAX_FIELD))
    }
}

/// Whether a tool steers the work or reports on it, but is not the work.
pub fn is_control_tool(tool: &str) -> bool {
    matches!(tool, "worker" | "done" | "criterion" | "ask_talker")
}

/// `describe_step` of a finished call: a failed one changed nothing.
pub fn finished_step(name: &str, args: &Value, is_ok: bool) -> String {
    let step = describe_step(name, args);
    if is_ok {
        step
    } else {
        format!("{step} (failed)")
    }
}

/// One step in one line of plain text: the tool and the arguments that show what changed.
pub fn describe_step(name: &str, args: &Value) -> String {
    let parsed;
    let value = match args {
        Value::String(text) => match serde_json::from_str::<Value>(text) {
            Ok(value) => {
                parsed = value;
                &parsed
            }
            Err(_) => return format!("{name}: {}", clip(text)),
        },
        value => value,
    };
    let Value::Object(object) = value else {
        return name.to_owned();
    };
    let fields: Vec<String> = object
        .iter()
        .filter_map(|(key, field)| {
            let text = match field {
                Value::Null => return None,
                Value::String(text) if text.is_empty() => return None,
                Value::String(text) => clip(text),
                field => clip(&stringify(field)),
            };
            Some(format!("{key}={text}"))
        })
        .collect();
    if fields.is_empty() {
        name.to_owned()
    } else {
        format!("{name}: {}", fields.join(" | "))
    }
}

fn kind(value: &Value) -> &str {
    value["type"].as_str().unwrap_or_default()
}

/// The step of a finished call of this product, alone or inside a worker's event.
fn own_step(event: &Value) -> Option<String> {
    let event = match kind(event) {
        "worker.event" => &event["event"],
        _ => event,
    };
    let call = &event["call"];
    let name = call["name"].as_str()?;
    (kind(event) == "tool.finished" && !is_control_tool(name)).then(|| {
        let is_ok = event["result"]["ok"].as_bool() != Some(false);
        finished_step(name, &call["args"], is_ok)
    })
}

fn step(call: &Value, args: &str) -> Option<String> {
    Some(describe_step(call["name"].as_str()?, &call[args]))
}

/// Tool calls in one stored record, in the producer's own format. Results are not read.
pub fn recorded_steps(id: TwinSourceId, value: &Value) -> Vec<String> {
    match id {
        TwinSourceId::Flecten => own_step(&value["event"]).into_iter().collect(),
        TwinSourceId::Codex => {
            let payload = &value["payload"];
            if kind(value) != "response_item"
                || !matches!(kind(payload), "function_call" | "custom_tool_call")
            {
                return Vec::new();
            }
            let args = if payload["arguments"].is_null() {
                "input"
            } else {
                "arguments"
            };
            step(payload, args).into_iter().collect()
        }
        _ => {
            let message = &value["message"];
            if message["role"] != "assistant" {
                return Vec::new();
            }
            message["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|part| match kind(part) {
                    // Claude Code and Command Code, then Oh My Pi.
                    "tool_use" => step(part, "input"),
                    "toolCall" => step(part, "arguments"),
                    _ => None,
                })
                .collect()
        }
    }
}

/// The end of a stretch of work matters most, so the oldest steps are the ones left out.
pub fn work_summary(steps: &[String]) -> String {
    let mut kept: Vec<&str> = Vec::new();
    let mut room = MAX_WORK;
    for step in steps.iter().rev().take(MAX_STEPS) {
        let cost = utf16::len(step) + 1;
        if cost > room {
            break;
        }
        kept.push(step);
        room -= cost;
    }
    kept.reverse();
    let skipped = steps.len() - kept.len();
    let note = format!("({skipped} earlier steps)");
    if skipped > 0 {
        kept.insert(0, &note);
    }
    kept.join("\n")
}
