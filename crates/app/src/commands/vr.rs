//! The pictures the headset client asks for: one request to a model beside the run of a chat,
//! paid by that chat.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_agent_services::{CompletionRequest, complete, usage_price};
use fl_base::{Abort, Error, Result, prompt, utf16};
use fl_config::{HarnessConfig, choice_target};
use fl_events::event::UsagePurpose;
use fl_events::{Event, EventKind};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Commands, Runtime, field};

const TIMEOUT: Duration = Duration::from_secs(120);

/// The scene requests on their way, by the id their sender gave them.
#[derive(Default)]
pub(crate) struct VrScenes(Mutex<HashMap<String, Abort>>);

impl VrScenes {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Abort>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn dispose(&self) {
        self.lock().values().for_each(Abort::cancel);
    }
}

struct Pending<'a>(&'a VrScenes, String);

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        self.0.lock().remove(&self.1);
    }
}

#[derive(Deserialize)]
struct Previous {
    code: String,
    error: String,
}

fn id(value: Option<&Value>) -> Result<String> {
    value
        .and_then(Value::as_str)
        .filter(|id| {
            id.len() == 36
                && id.bytes().enumerate().all(|(at, byte)| match at {
                    8 | 13 | 18 | 23 => byte == b'-',
                    _ => byte.is_ascii_hexdigit(),
                })
        })
        .map(str::to_owned)
        .ok_or_else(|| Error::invalid("id: must be a UUID"))
}

fn limited(text: &str, key: &str, max: usize) -> Result<()> {
    if utf16::len(text) > max {
        return Err(Error::invalid(format!("{key}: at most {max} characters")));
    }
    Ok(())
}

/// The first fenced block of a reply, else all of it.
fn code_of(reply: &str) -> &str {
    let mut at = 0;
    let mut open: Option<(char, usize, usize)> = None;
    for line in reply.split_inclusive('\n') {
        let mark = line.trim_start().chars().next();
        let run = line.trim_start().chars().take_while(|c| Some(*c) == mark);
        let run = run.count();
        match (open, mark) {
            (None, Some(mark @ ('`' | '~'))) if run >= 3 => {
                open = Some((mark, run, at + line.len()));
            }
            (Some((fence, length, start)), Some(mark))
                if mark == fence && run >= length && line.trim().len() == run =>
            {
                return reply[start..at].trim_end_matches('\n');
            }
            _ => {}
        }
        at += line.len();
    }
    match open {
        Some((.., start)) => &reply[start..],
        None => reply.trim(),
    }
}

/// The model set for scenes, else the one of the chat; its requests are not sent again.
fn scene_config(mut config: HarnessConfig) -> (HarnessConfig, CompletionRequest) {
    let choice = config.vr.as_ref().and_then(|vr| vr.scene.as_ref());
    let target = choice.and_then(|choice| {
        choice_target(
            &config,
            &choice.provider,
            &choice.model,
            choice.reasoning,
            choice.variant.as_deref(),
        )
    });
    let asked = CompletionRequest {
        provider: target
            .as_ref()
            .map_or(&config.provider, |t| &t.provider)
            .clone(),
        model: target.as_ref().map_or(&config.model, |t| &t.model).clone(),
        reasoning: target
            .as_ref()
            .map_or(config.reasoning, |t| Some(t.reasoning)),
        variant: target.map_or_else(|| config.variant.clone(), |t| t.variant),
        system: prompt!("vr-scene.md", trim).to_string(),
        content: String::new(),
        max_tokens: u64::MAX,
        max_text: usize::MAX,
    };
    if let Some(provider) = config.providers.get_mut(&asked.provider) {
        provider.transport.get_or_insert_default().retries = Some(0);
    }
    config.provider.clone_from(&asked.provider);
    config.model.clone_from(&asked.model);
    config.variant.clone_from(&asked.variant);
    (config, asked)
}

async fn scene(rt: Arc<Runtime>, input: fl_ports::CommandInput) -> Result<Value> {
    let id = id(input.get("id"))?;
    let question: String =
        field(&input, "question")?.ok_or_else(|| Error::invalid("question: required"))?;
    let answer: String =
        field(&input, "answer")?.ok_or_else(|| Error::invalid("answer: required"))?;
    let materials: Option<String> = field(&input, "materials")?;
    let previous: Option<Previous> = field(&input, "previous")?;
    let language: Option<String> = field(&input, "language")?;
    limited(&question, "question", 8000)?;
    limited(&answer, "answer", 20_000)?;
    limited(
        materials.as_deref().unwrap_or_default(),
        "materials",
        12_000,
    )?;
    if let Some(previous) = &previous {
        limited(&previous.code, "previous.code", 60_000)?;
        limited(&previous.error, "previous.error", 4000)?;
    }
    if language
        .as_deref()
        .is_some_and(|tag| !fl_config::is_language_tag(tag))
    {
        return Err(Error::invalid("language: use a BCP 47 language tag"));
    }
    let app = &rt.app;
    let session_id = input.optional_id("sessionId")?.map(str::to_owned);
    let session_id = session_id
        .or_else(|| app.pool.focused())
        .ok_or_else(|| Error::invalid("No active session."))?;
    let signal = Abort::new();
    let _pending = {
        let mut pending = app.vr.lock();
        if pending.contains_key(&id) {
            return Err(Error::invalid("Scene request already in progress."));
        }
        pending.insert(id.clone(), signal.clone());
        Pending(&app.vr, id)
    };
    let signal = signal.with_timeout(TIMEOUT);
    let held = app.pool.hold_handle(session_id.clone()).await?;
    signal.check()?;
    let config = app
        .state
        .models
        .apply(&app.state.config.get(), Some(&session_id));
    let (config, mut asked) = scene_config((*config).clone());
    let mut sections = vec![
        format!("## The person said\n\n{question}"),
        format!("## You answered\n\n{answer}"),
    ];
    if let Some(materials) = materials.filter(|text| !text.is_empty()) {
        sections.push(format!("## What you can show\n\n{materials}"));
    }
    if let Some(previous) = previous {
        let code = fl_base::markdown::markdown_code(&previous.code, "js");
        sections.push(format!("## Your previous scene\n\n{code}"));
        sections.push(format!("## It failed with\n\n{}", previous.error));
    }
    if let Some(language) = language {
        sections.push(format!("## Language\n\n{language}"));
    }
    asked.content = sections.join("\n\n");
    let price = usage_price(&config);
    let done = complete(&config, &app.state.make, asked, signal).await?;
    let purpose = Some(UsagePurpose::VrScene);
    let (provider, model) = (Some(config.provider.clone()), Some(config.model.clone()));
    let receipt = match done.usage {
        Some(usage) => EventKind::Usage {
            usage,
            purpose,
            provider,
            model,
            duration_ms: Some(done.duration_ms),
        },
        None => EventKind::UsageUnavailable {
            purpose,
            provider,
            model,
        },
    };
    held.handle
        .account_usage(Event::new(&session_id, receipt), price);
    held.handle.flush().await?;
    let code = code_of(&done.text);
    let is_none = matches!(code.trim(), "" | "none");
    Ok(json!({ "code": (!is_none).then_some(code) }))
}

pub(super) fn add(commands: &mut Commands) {
    commands.on("vr.scene", scene);
    commands.on("vr.cancel", |rt, input| async move {
        if let Some(signal) = rt.app.vr.lock().get(&id(input.get("id"))?) {
            signal.cancel();
        }
        Ok(json!({}))
    });
}

#[cfg(test)]
mod tests {
    use super::code_of;

    #[test]
    fn the_scene_is_the_first_block_of_the_reply() {
        assert_eq!(
            code_of("Here.\n```js\nscene.add(a)\n\n```\n```\nb\n```"),
            "scene.add(a)"
        );
        assert_eq!(code_of("````\n```\n````"), "```");
        assert_eq!(code_of(" none \n"), "none");
        assert_eq!(code_of("~~~\nopen"), "open");
    }
}
