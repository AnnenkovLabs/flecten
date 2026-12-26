//! One run of one hook: its answer, whether it blocks and what is reported.

use std::time::Instant;

use fl_base::Abort;
use fl_base::json::JsonObject;
use fl_base::redact::{Redactor, is_sensitive_key};
use fl_base::strings::trim;
use fl_base::utf16;
use fl_events::hooks::{HookDefinition, HookInput, HookName, HookResponse, SubagentPhase};
use fl_proto::hooks::{HookDecision, HookResponseFormat, HookRun, hook_can_block};
use serde_json::Value;

use crate::capture::execute;

const MAX_REPORTED_OUTPUT: usize = 4000;
const RESPONSE_KEYS: [&str; 5] = [
    "decision",
    "reason",
    "additionalContext",
    "updatedInput",
    "updatedOutput",
];

pub(crate) struct Completed {
    pub run: HookRun,
    pub reason: Option<String>,
    pub context: Option<String>,
    pub updated_input: Option<JsonObject>,
    pub updated_output: Option<String>,
}

impl Completed {
    pub fn blocked(&self) -> bool {
        self.run.blocked == Some(true)
    }
}

/// Whether this event may be denied; the end of a subagent cannot.
pub(crate) fn can_block(event: HookName, input: &HookInput) -> bool {
    let ended = input
        .subagent
        .as_ref()
        .is_some_and(|s| s.phase == SubagentPhase::Stop);
    hook_can_block(event) && !(event == HookName::Subagent && ended)
}

fn parse(stdout: &str) -> Result<Option<HookResponse>, String> {
    let text = trim(stdout);
    if text.is_empty() {
        return Ok(None);
    }
    let value: Value =
        fl_base::json::from_str(text).map_err(|error| format!("invalid hook JSON: {error}"))?;
    let invalid = |detail: String| format!("invalid hook response: {detail}");
    let Value::Object(fields) = &value else {
        return Err(invalid("expected an object".into()));
    };
    if let Some((key, _)) = fields
        .iter()
        .find(|(key, value)| value.is_null() || !RESPONSE_KEYS.contains(&key.as_str()))
    {
        return Err(invalid(format!("unexpected value of {key}")));
    }
    fl_base::json::read(value)
        .map(Some)
        .map_err(|error| invalid(error.to_string()))
}

/// Masks the secrets the hook itself was given.
fn scrubber(hook: &HookDefinition) -> Redactor {
    let env = hook.configuration.env.iter().flatten();
    let known: Vec<String> = env
        .filter(|(key, _)| is_sensitive_key(key))
        .chain(hook.configuration.headers.iter().flatten())
        .map(|(_, value)| value.clone())
        .collect();
    Redactor::new(&known)
}

fn clip(text: &str) -> String {
    utf16::head(text, MAX_REPORTED_OUTPUT).to_owned()
}

pub(crate) async fn run_one(
    hook: HookDefinition,
    event: HookName,
    index: usize,
    input: &HookInput,
    signal: &Abort,
    is_async: bool,
) -> Completed {
    let can_block = can_block(event, input);
    let strict = hook.configuration.fail_closed;
    let started = Instant::now();
    let captured = execute(&hook, event, input, signal).await;
    let parsed = if hook.configuration.response_format == Some(HookResponseFormat::Text) {
        Ok(None)
    } else {
        parse(&captured.stdout)
    };

    let deliberate_deny = captured.exit_code == 2
        && !captured.timed_out
        && !captured.aborted
        && captured.error.is_none();
    let failure = captured.error.clone().or_else(|| {
        if captured.timed_out {
            Some("hook timed out".into())
        } else if captured.aborted {
            Some("hook aborted".into())
        } else if captured.exit_code != 0 && !deliberate_deny {
            Some(format!("hook exited with code {}", captured.exit_code))
        } else {
            parsed.as_ref().err().cloned()
        }
    });

    let response = match parsed {
        Ok(response) if failure.is_none() => response.unwrap_or_default(),
        _ => HookResponse::default(),
    };
    let denied = (deliberate_deny || response.decision == Some(HookDecision::Deny)) && can_block;
    let strict_blocked = strict && failure.is_some() && can_block && !denied;
    let blocked = denied || strict_blocked;

    let reason = if denied {
        let stated = [
            response.reason.as_deref().unwrap_or_default(),
            &captured.stderr,
        ]
        .into_iter()
        .map(trim)
        .find(|text| !text.is_empty());
        Some(stated.map_or_else(
            || format!("Hook {} denied the operation", event.as_str()),
            str::to_owned,
        ))
    } else {
        failure
            .as_ref()
            .filter(|_| strict_blocked)
            .map(|failure| format!("Hook {} failed closed: {failure}", event.as_str()))
    };

    let secrets = scrubber(&hook);
    let scrub = |text: &str| secrets.string(text).into_owned();
    let printed = [&captured.stderr, &captured.stdout]
        .into_iter()
        .map(|text| trim(text))
        .find(|text| !text.is_empty())
        .map(scrub)
        .filter(|text| !text.is_empty());
    let cut = printed
        .as_deref()
        .is_some_and(|text| utf16::len(text) > MAX_REPORTED_OUTPUT);
    let ok = failure.is_none() && !blocked;
    let error = failure.or_else(|| blocked.then(|| "hook denied the operation".to_owned()));
    let run = HookRun {
        event,
        index: index as u64,
        id: hook.configuration.id.clone().filter(|id| !id.is_empty()),
        name: hook
            .configuration
            .name
            .as_deref()
            .filter(|name| !name.is_empty())
            .map(scrub),
        source: hook.source.clone(),
        ok,
        blocked: Some(blocked),
        decision: response.decision,
        duration_ms: (started.elapsed().as_secs_f64() * 1000.0).round(),
        output: printed.as_deref().map(clip),
        error: error.map(|error| clip(&scrub(&error))),
        is_async: is_async.then_some(true),
        exit_code: Some(f64::from(captured.exit_code)),
        timed_out: Some(captured.timed_out),
        aborted: Some(captured.aborted),
        output_truncated: Some(captured.truncated || cut),
    };
    Completed {
        run,
        reason: reason.map(|reason| clip(&scrub(&reason))),
        context: response
            .additional_context
            .as_deref()
            .filter(|c| !c.is_empty())
            .map(scrub),
        updated_input: response.updated_input,
        updated_output: response.updated_output.as_deref().map(scrub),
    }
}
