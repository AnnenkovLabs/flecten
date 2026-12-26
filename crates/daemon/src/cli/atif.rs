//! The trajectory format of agent benchmarks (ATIF).

use std::collections::HashMap;

use fl_base::time;
use serde_json::{Map, Value, json};

/// An event of the run with the time it came.
pub(super) struct Collected {
    pub event: Value,
    pub ts: String,
}

pub(super) struct Trajectory<'a> {
    pub session_id: &'a str,
    pub provider: &'a str,
    pub model: &'a str,
    pub prompt: &'a str,
    pub events: &'a [Collected],
    pub result: &'a Value,
}

fn full_model(provider: &str, model: &str) -> String {
    match provider {
        "" => model.to_owned(),
        _ => format!("{provider}/{model}"),
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn add(metrics: &mut Map<String, Value>, key: &str, more: u64) {
    let sum = metrics.get(key).and_then(Value::as_u64).unwrap_or(0) + more;
    metrics.insert(key.to_owned(), sum.into());
}

fn metrics(step: &mut Value) -> Option<&mut Map<String, Value>> {
    let fields = step.as_object_mut()?;
    fields
        .entry("metrics")
        .or_insert_with(|| json!({}))
        .as_object_mut()
}

pub(super) fn trajectory(input: Trajectory<'_>) -> Value {
    let model = full_model(input.provider, input.model);
    let mut current = model.clone();
    let mut steps: Vec<Value> = Vec::new();
    let mut by_call: HashMap<String, usize> = HashMap::new();
    let mut user_added = false;
    let mut latest: Option<usize> = None;
    let mut last_cost = 0.0;

    for Collected { event, ts } in input.events {
        match text(&event["type"]) {
            "session.started" => {
                current = full_model(text(&event["provider"]), text(&event["model"]));
                if !user_added {
                    user_added = true;
                    let said = match text(&event["prompt"]) {
                        "" => input.prompt,
                        said => said,
                    };
                    steps.push(json!({
                        "step_id": 1, "timestamp": ts, "source": "user", "message": said,
                    }));
                }
            }
            "message.finished" => {
                let calls = event["toolCalls"].as_array().cloned().unwrap_or_default();
                let message = match text(&event["text"]) {
                    "" => text(&event["summary"]),
                    said => said,
                };
                let mut step = json!({
                    "step_id": steps.len() + 1,
                    "timestamp": ts,
                    "source": "agent",
                    "model_name": current,
                    "message": message,
                });
                if !text(&event["reasoning"]).is_empty() {
                    step["reasoning_content"] = event["reasoning"].clone();
                }
                if !calls.is_empty() {
                    let listed: Vec<Value> = calls
                        .iter()
                        .map(|call| {
                            json!({
                                "tool_call_id": call["id"],
                                "function_name": call["name"],
                                "arguments": call["args"],
                            })
                        })
                        .collect();
                    step["tool_calls"] = listed.into();
                }
                steps.push(step);
                latest = Some(steps.len() - 1);
                for call in &calls {
                    by_call.insert(text(&call["id"]).to_owned(), steps.len() - 1);
                }
            }
            "tool.finished" => {
                let id = text(&event["call"]["id"]);
                let Some(at) = by_call.get(id).copied().or(latest) else {
                    continue;
                };
                let result = &event["result"];
                let content = match result["ok"].as_bool() {
                    Some(true) => text(&result["output"]).to_owned(),
                    _ => [text(&result["error"]), text(&result["output"])]
                        .into_iter()
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                };
                let entry = json!({ "source_call_id": id, "content": content });
                let step = &mut steps[at];
                match step["observation"]["results"].as_array_mut() {
                    Some(results) => results.push(entry),
                    None => step["observation"] = json!({ "results": [entry] }),
                }
            }
            "usage" => {
                let Some(metrics) = latest.and_then(|at| metrics(&mut steps[at])) else {
                    continue;
                };
                let usage = &event["usage"];
                for (key, field) in [
                    ("prompt_tokens", "input"),
                    ("completion_tokens", "output"),
                    ("cached_tokens", "cached"),
                ] {
                    add(metrics, key, usage[field].as_u64().unwrap_or(0));
                }
            }
            "budget" => {
                let Some(cost) = event["budget"]["spent"]["costUsd"].as_f64() else {
                    continue;
                };
                let Some(at) = latest else { continue };
                let delta = (cost - last_cost).max(0.0);
                last_cost = cost;
                if let Some(metrics) = metrics(&mut steps[at]) {
                    let sum = metrics
                        .get("cost_usd")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0);
                    metrics.insert("cost_usd".into(), (sum + delta).into());
                }
            }
            _ => {}
        }
    }

    if !user_added {
        let first = json!({
            "step_id": 1, "timestamp": time::now_iso(), "source": "user", "message": input.prompt,
        });
        steps.insert(0, first);
        for (index, step) in steps.iter_mut().enumerate().skip(1) {
            step["step_id"] = (index + 1).into();
        }
    }
    let summary = text(&input.result["summary"]);
    if latest.is_none() && !summary.is_empty() {
        steps.push(json!({
            "step_id": steps.len() + 1,
            "timestamp": time::now_iso(),
            "source": "agent",
            "model_name": current,
            "message": summary,
        }));
    }

    let usage = &input.result["usage"];
    let budget = &input.result["budget"];
    let cost = [
        &budget["spent"]["costUsd"],
        &budget["accounting"]["knownCostUsd"],
    ]
    .into_iter()
    .find(|cost| !cost.is_null());
    let mut totals = json!({
        "total_prompt_tokens": usage["input"],
        "total_completion_tokens": usage["output"],
        "total_cached_tokens": usage["cached"].as_u64().unwrap_or(0),
    });
    if let Some(cost) = cost {
        totals["total_cost_usd"] = cost.clone();
    }
    totals["total_steps"] = steps.len().into();
    json!({
        "schema_version": "ATIF-v1.2",
        "session_id": input.session_id,
        "agent": { "name": "flecten", "version": env!("CARGO_PKG_VERSION"), "model_name": model },
        "steps": steps,
        "final_metrics": totals,
        "extra": {
            "stop_reason": input.result["stopReason"],
            "pass": input.result["pass"],
            "turns": input.result["turns"],
        },
    })
}
