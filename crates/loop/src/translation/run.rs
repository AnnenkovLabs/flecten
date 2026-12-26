//! The translation of one run.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use fl_base::error::codes;
use fl_base::strings::trim;
use fl_base::{Abort, BoxFuture, Error, Result, prompt};
use fl_events::Message;
use fl_events::message::WorkingLanguage;
use fl_ports::{
    LanguageStart, PromptTextPart, RunLanguage, SessionLanguage, StartLanguage, TranslatedSystem,
    Translation,
};
use fl_prompt::goal::parse_completion_signal;

use super::tag::{UNKNOWN, canonical_tag, is_english};
use crate::parts::lock;

const MAX_OUTPUTS: usize = 128;
/// The setting that follows the language of the messages.
const AUTO: &str = "auto";

/// Every run has its own display language, so chats that run at the same time never change each
/// other's.
pub struct LanguageRun {
    start: LanguageStart,
    language: Mutex<String>,
    outputs: Mutex<HashMap<String, String>>,
    /// After the first failure the run goes on in English.
    has_failed: AtomicBool,
}

/// Starts a [`LanguageRun`] for a run of a session.
pub fn start_language() -> StartLanguage {
    Arc::new(|start| Arc::new(LanguageRun::new(start)))
}

fn known_language(message: Option<&Message>) -> Option<String> {
    let language = message?.as_user()?.source_language.clone()?;
    (language != UNKNOWN).then_some(language)
}

impl LanguageRun {
    /// A run whose user reads English until `prepare` finds the language.
    pub fn new(start: LanguageStart) -> Self {
        Self {
            start,
            language: Mutex::new("en".to_owned()),
            outputs: Mutex::default(),
            has_failed: AtomicBool::new(false),
        }
    }

    async fn to_english(&self, text: &str, subject: &str) -> Result<Translation> {
        let LanguageStart {
            options,
            signal,
            on_usage,
            ..
        } = &self.start;
        let translated = options
            .client
            .translate(text, "en", signal.clone(), on_usage.clone())
            .await;
        match translated {
            Ok(translated) => Ok(translated),
            Err(error) => {
                signal.check()?;
                let is_told = ![codes::INTERNAL, codes::INVALID_JSON].contains(&error.code);
                let reason = if is_told {
                    error.message.clone()
                } else {
                    "Model returned an incomplete or invalid translation.".to_owned()
                };
                let (provider, model) = (&options.provider_id, options.client.model());
                let message =
                    format!("Could not translate {subject} ({provider} / {model}). {reason}");
                Err(Error::new(codes::PROVIDER_FAILED, message).with_source(error))
            }
        }
    }

    async fn translate_history(&self, history: &mut [Message]) -> Result<()> {
        for message in history {
            match message {
                Message::User(message) if message.working_language.is_none() => {
                    let translated = self.to_english(&message.content, "request").await?;
                    message.content = translated.text;
                    message.working_language = Some(WorkingLanguage::English);
                    message.source_language.get_or_insert(translated.language);
                }
                Message::Assistant(message) if message.working_language.is_none() => {
                    let content = self.to_english(&message.content, "request").await?;
                    if !message.reasoning.is_empty() {
                        message.reasoning = self.input(&message.reasoning).await?;
                    }
                    message.content = content.text;
                    message.working_language = Some(WorkingLanguage::English);
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl RunLanguage for LanguageRun {
    fn language(&self) -> String {
        lock(&self.language).clone()
    }

    fn input<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move { Ok(self.to_english(text, "request").await?.text) })
    }

    fn output<'a>(&'a self, text: &'a str, signal: Abort) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let language = self.language();
            let is_kept = trim(text).is_empty()
                || self.has_failed.load(Ordering::Relaxed)
                || is_english(&language);
            if is_kept {
                return Ok(text.to_owned());
            }
            if let Some(known) = lock(&self.outputs).get(text) {
                return Ok(known.clone());
            }
            let on_usage = self.start.on_usage.clone();
            let client = &self.start.options.client;
            let translated = client
                .translate(text, &language, signal.clone(), on_usage)
                .await;
            match translated {
                Ok(translated) => {
                    self.remember(text, &translated.text);
                    Ok(translated.text)
                }
                Err(error) => {
                    if !signal.is_aborted() && !self.has_failed.swap(true, Ordering::Relaxed) {
                        (self.start.on_failure)();
                    }
                    Err(error)
                }
            }
        })
    }

    fn display<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let signal = self.start.signal.clone();
            match self.output(text, signal.clone()).await {
                Ok(display) => Ok(display),
                Err(_) => signal.check().map(|()| text.to_owned()),
            }
        })
    }

    fn remember(&self, text: &str, display: &str) {
        let mut outputs = lock(&self.outputs);
        if outputs.len() >= MAX_OUTPUTS {
            outputs.clear();
        }
        outputs.insert(text.to_owned(), display.to_owned());
        let (original, localized) = (
            parse_completion_signal(text),
            parse_completion_signal(display),
        );
        if original.complete && localized.complete {
            outputs.insert(original.summary, localized.summary);
            outputs.insert(original.text, localized.text);
        }
    }
}

impl SessionLanguage for LanguageRun {
    fn prepare<'a>(
        &'a self,
        prompt: &'a str,
        input: &'a str,
        history: &'a mut Vec<Message>,
        resumed: bool,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let translated = self.to_english(prompt, "request").await?;
            self.translate_history(history).await?;
            let setting = &self.start.options.language;
            let language = if setting == AUTO {
                let own = Some(translated.language).filter(|language| language != UNKNOWN);
                let last = history.iter().rfind(|message| message.as_user().is_some());
                let previous = known_language(last).filter(|_| resumed || own.is_none());
                previous.or(own).unwrap_or_else(|| "en".to_owned())
            } else {
                let unknown = || {
                    let message = format!("Unknown translation language {setting}");
                    Error::new(codes::INVALID_INPUT, message)
                };
                canonical_tag(setting).ok_or_else(unknown)?
            };
            *lock(&self.language) = language;
            if input == prompt {
                return Ok(translated.text);
            }
            self.input(input).await
        })
    }

    fn system<'a>(
        &'a self,
        system: &'a str,
        parts: Option<&'a [PromptTextPart]>,
    ) -> BoxFuture<'a, Result<TranslatedSystem>> {
        Box::pin(async move {
            let whole = [PromptTextPart {
                text: system.to_owned(),
                ..PromptTextPart::default()
            }];
            let parts = parts.unwrap_or(&whole);
            if joined(parts) != system {
                return Err(Error::new(
                    codes::PROVIDER_FAILED,
                    "System prompt parts do not match the assembled text",
                ));
            }
            let (mut fixed, mut dynamic) = (Vec::new(), Vec::new());
            for part in parts {
                let text = if part.english {
                    part.text.clone()
                } else {
                    self.to_english(&part.text, "system instructions")
                        .await?
                        .text
                };
                let translated = PromptTextPart {
                    text,
                    english: true,
                    ..*part
                };
                if part.dynamic {
                    dynamic.push(translated);
                } else {
                    fixed.push(translated);
                }
            }
            fixed.push(PromptTextPart {
                text: prompt!("translation-worker.md", trim).to_string(),
                english: true,
                ..PromptTextPart::default()
            });
            fixed.append(&mut dynamic);
            Ok(TranslatedSystem {
                text: joined(&fixed),
                parts: fixed,
            })
        })
    }

    fn for_run(self: Arc<Self>) -> Arc<dyn RunLanguage> {
        self
    }
}

fn joined(parts: &[PromptTextPart]) -> String {
    let texts: Vec<&str> = parts.iter().map(|part| part.text.as_str()).collect();
    texts.join("\n\n")
}
