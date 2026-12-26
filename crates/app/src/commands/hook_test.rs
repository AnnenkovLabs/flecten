//! The test of a hook that the interface asks for. It runs the draft, even a disabled one, without
//! saving it.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, Error, Result};
use fl_config::HarnessConfig;
use fl_events::approval::PermissionPolicy;
use fl_events::hooks::{
    BatchedTool, CompactHookPayload, CompactHookReason, HookDefinition, HookDefinitions, HookInput,
    NotificationHookPayload, NotificationLevel, PermissionHookPayload, SubagentHookPayload,
    SubagentPhase, ToolBatchHookPayload,
};
use fl_hooks::{create_hook_runner, hook_matches};
use fl_ports::CommandInput;
use fl_proto::hooks::{
    HookConfiguration, HookName, HookPermissionAction, HookSample, HookTestResult,
};
use serde_json::{Map, Value};

use super::field;

const TEXT: &str = "Hook test";
const TOOL_MAX: usize = 128;

/// The payload this event has in a real run, so that conditions see realistic data.
fn sample_input(event: HookName, cwd: &Path, sample: HookSample) -> Result<HookInput> {
    let base = HookInput {
        session_id: "s_hook-test".into(),
        cwd: cwd.to_string_lossy().into_owned(),
        ..HookInput::default()
    };
    let tool = sample.tool_name.unwrap_or_else(|| "read".into());
    let prompt = sample.prompt.unwrap_or_else(|| TEXT.into());
    let given = [("path", &sample.path), ("command", &sample.command)];
    let args: Map<String, Value> = given
        .into_iter()
        .filter_map(|(key, value)| {
            let value = value.as_ref().filter(|value| !value.is_empty())?;
            Some((key.to_owned(), value.as_str().into()))
        })
        .collect();
    let args = Value::Object(args);
    let call = HookInput {
        tool_name: Some(tool.clone()),
        tool_args: Some(args.clone()),
        ..base.clone()
    };
    Ok(match event {
        HookName::SessionStart | HookName::UserPromptSubmit => HookInput {
            prompt: Some(prompt),
            ..base
        },
        HookName::PreToolUse => call,
        HookName::PostToolUse => HookInput {
            tool_ok: Some(sample.tool_ok.unwrap_or(true)),
            tool_output: Some(TEXT.into()),
            ..call
        },
        HookName::PostToolUseFailure => HookInput {
            tool_ok: Some(false),
            tool_output: Some("Hook test error".into()),
            ..call
        },
        HookName::Permission => {
            let action = sample
                .permission_action
                .unwrap_or(HookPermissionAction::Read);
            let is_shell = action == HookPermissionAction::Shell;
            let target = if is_shell {
                sample.command
            } else {
                sample.path
            };
            let permission = PermissionHookPayload {
                action: fl_base::json::from_value(serde_json::to_value(action)?)?,
                policy: PermissionPolicy::Allow,
                tool: Some(tool),
                target: target.filter(|target| !target.is_empty()),
                reason: None,
            };
            HookInput {
                permission: Some(permission),
                ..call
            }
        }
        HookName::Compact | HookName::PostCompact => HookInput {
            compact: Some(CompactHookPayload {
                reason: CompactHookReason::Manual,
                summary: TEXT.into(),
                tokens_before: Some(100),
                tokens_after: Some(50),
            }),
            ..base
        },
        HookName::Notification => HookInput {
            notification: Some(NotificationHookPayload {
                level: NotificationLevel::Info,
                message: TEXT.into(),
                code: Some("test".into()),
            }),
            ..base
        },
        HookName::Subagent => HookInput {
            tool_name: Some("task".into()),
            tool_args: Some(serde_json::json!({ "agent": "scout", "prompt": prompt })),
            subagent: Some(SubagentHookPayload {
                agent: "scout".into(),
                phase: SubagentPhase::Start,
                task: Some(prompt),
                output: None,
                ok: None,
            }),
            ..base
        },
        HookName::ToolBatch => HookInput {
            tool_batch: Some(ToolBatchHookPayload {
                tools: vec![BatchedTool {
                    name: tool,
                    args: Some(args),
                }],
                parallel: false,
            }),
            ..base
        },
        HookName::Stop | HookName::SessionEnd => HookInput {
            stop_reason: Some("end".into()),
            ..base
        },
    })
}

/// Runs the hook that the command gives, or the saved one it names.
pub(super) async fn test_hook(
    cwd: &Path,
    config: &HarnessConfig,
    input: CommandInput,
) -> Result<HookTestResult> {
    let event: Option<HookName> = field(&input, "event")?;
    let event = event.ok_or_else(|| Error::invalid("event is required"))?;
    let index: Option<u64> = field(&input, "index")?;
    let draft = input.get("hook").cloned().map(HookConfiguration::parse);
    let mut sample = match input.get("sample") {
        Some(sample) => HookSample::parse(sample.clone())?,
        None => HookSample::default(),
    };
    // Callers can also name just the tool of a saved hook.
    if let Some(tool) = field::<String>(&input, "toolName")? {
        if !(1..=TOOL_MAX).contains(&fl_base::utf16::len(&tool)) {
            return Err(Error::invalid("toolName is invalid"));
        }
        sample.tool_name = Some(tool);
    }
    let hook = match (draft, index) {
        (Some(draft), _) => Some(draft?),
        (None, Some(index)) => {
            let index = usize::try_from(index).unwrap_or(usize::MAX);
            config.hooks.get(event).get(index).cloned()
        }
        (None, None) => {
            return Err(Error::invalid(
                "Provide a draft hook or the index of a saved hook",
            ));
        }
    };
    let hook = hook.ok_or_else(|| {
        Error::invalid("Hook not found. Choose an existing hook or provide a draft.")
    })?;
    let sample = sample_input(event, cwd, sample)?;
    let matched = hook_matches(&hook, &sample);
    let limit = Duration::from_millis(hook.timeout_ms + 500);
    let definition = HookDefinition {
        configuration: HookConfiguration {
            enabled: true,
            is_async: false,
            ..hook
        },
        source: None,
    };
    let definitions = Arc::new(HookDefinitions::from([(event, vec![definition])]));
    let runner = create_hook_runner(Arc::new(move || definitions.clone()), None);
    let outcome = runner.run(event, sample, Abort::timeout(limit)).await;
    let mut runs = outcome.runs;
    for run in &mut runs {
        run.index = index.unwrap_or_default();
    }
    Ok(HookTestResult {
        matched,
        blocked: outcome.blocked,
        reason: outcome.reason,
        context: outcome.context,
        runs,
    })
}

#[cfg(test)]
mod tests {
    use fl_base::testing::temp_dir;
    use fl_config::parse_config;
    use serde_json::json;

    use super::*;

    async fn run(config: Value, fields: Value) -> Result<HookTestResult> {
        let cwd = temp_dir();
        let mut input = json!({ "type": "hooks.test" });
        for (key, value) in fields.as_object().unwrap() {
            input[key] = value.clone();
        }
        let input = CommandInput::parse(input).unwrap();
        test_hook(&cwd, &parse_config(config).unwrap(), input).await
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_disabled_draft_runs_with_the_payload_of_its_event() {
        let command = r#"grep -q '"toolName":"write"' && echo '{"decision":"deny","reason":"No"}'"#;
        let hook = json!({ "command": command, "enabled": false, "matcher": { "tool": "write" } });
        let sample = json!({ "toolName": "write", "path": "src/main.ts" });
        let fields = json!({ "event": "preToolUse", "hook": hook, "sample": sample });
        let result = run(json!({}), fields).await.unwrap();
        assert!(result.matched && result.blocked);
        assert_eq!(result.reason.as_deref(), Some("No"));

        let fields = json!({ "event": "preToolUse", "hook": hook, "toolName": "read" });
        let result = run(json!({}), fields).await.unwrap();
        assert!(!result.matched && result.runs.is_empty());

        let batch = r#""toolBatch":{"tools":[{"name":"bash","args":{"command":"bun test"}}],"parallel":false}"#;
        let hook = json!({ "command": format!("grep -qF '{batch}'"), "failClosed": true,
            "matcher": { "tool": "bash", "command": "bun test" } });
        for (tool, matched) in [("bash", true), ("read", false)] {
            let sample = json!({ "toolName": tool, "command": "bun test" });
            let fields = json!({ "event": "toolBatch", "hook": hook, "sample": sample });
            let result = run(json!({}), fields).await.unwrap();
            assert_eq!(
                (result.matched, result.runs.len()),
                (matched, usize::from(matched))
            );
            assert!(!result.blocked && result.runs.iter().all(|run| run.ok));
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_saved_hook_keeps_its_index_and_an_observer_does_not_block() {
        let hook = json!({ "command": "echo '{\"decision\":\"deny\"}'" });
        let config = json!({ "hooks": { "postToolUse": [hook, hook] } });
        let fields = json!({ "event": "postToolUse", "index": 1 });
        let result = run(config, fields).await.unwrap();
        assert!(result.matched && !result.blocked);
        assert_eq!((result.runs.len(), result.runs[0].index), (1, 1));
    }

    #[tokio::test]
    async fn what_is_no_hook_is_refused() {
        for (fields, text) in [
            (json!({}), "event is required"),
            (json!({ "event": "stop" }), "Provide a draft hook"),
            (json!({ "event": "stop", "index": 3 }), "Hook not found"),
            (
                json!({ "event": "stop", "hook": { "type": "http", "url": "file:///etc/passwd" } }),
                "",
            ),
            (
                json!({ "event": "stop", "hook": { "command": "true" }, "sample": { "x": 1 } }),
                "",
            ),
        ] {
            let error = run(json!({}), fields).await.unwrap_err();
            assert!(error.to_string().contains(text), "{error}");
        }
    }
}
