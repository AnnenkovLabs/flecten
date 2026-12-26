//! Asks a model for translations.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fl_base::error::codes;
use fl_base::markdown::markdown_data;
use fl_base::strings::trim;
use fl_base::{Abort, BoxFuture, Error, Result, prompt, schema, utf16};
use fl_events::provider::{ModelEvent, ModelRequest, StopReason, ToolChoice, ToolSchema};
use fl_events::{Message, Usage};
use fl_ports::{ModelProvider, Translation, TranslationUsage, Translator};
use fl_proto::reasoning_effort::ReasoningEffort;
use futures_util::StreamExt;
use indexmap::IndexMap;
use serde::Deserialize;

use super::document::TranslationDocument;
use super::tag::{UNKNOWN, detected_language};
use crate::parts::lock;

const MAX_INPUT: usize = 1_000_000;
/// Text of one request in UTF-16 units.
const MAX_BATCH: usize = 6000;
const MIN_OUTPUT_TOKENS: u64 = 1024;
const DEFAULT_OUTPUT_TOKENS: u64 = 16_384;
/// Extra output for a model that thinks before its translation.
const THINKING_TOKENS: u64 = 4096;
const MAX_CACHED: usize = 256;
const MAX_CACHED_TEXT: usize = 32_000;

type OnUsage = Arc<dyn Fn(TranslationUsage) + Send + Sync>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reply {
    source_language: String,
    all_english: bool,
    texts: Vec<String>,
}

/// The translation of one batch.
struct Batch {
    language: String,
    /// Nothing when all of it is English already.
    texts: Option<Vec<String>>,
}

/// Translates through a model of the settings.
pub struct TranslationClient {
    provider: Arc<dyn ModelProvider>,
    timeout: Duration,
    max_output_tokens: u64,
    // shortcut: bounded and only of this process; keep translations on disk if repeated starts of
    // the app dominate the cost.
    cache: Mutex<IndexMap<(String, String), Translation>>,
}

fn failed(message: impl Into<String>) -> Error {
    Error::new(codes::PROVIDER_FAILED, message)
}

impl TranslationClient {
    /// `max_output_tokens` is the output limit of the model, 16384 when unknown.
    pub fn new(
        provider: Arc<dyn ModelProvider>,
        timeout: Duration,
        max_output_tokens: Option<u64>,
    ) -> Self {
        Self {
            provider,
            timeout,
            max_output_tokens: max_output_tokens.unwrap_or(DEFAULT_OUTPUT_TOKENS),
            cache: Mutex::default(),
        }
    }

    async fn translate_text(
        &self,
        text: &str,
        target: &str,
        signal: &Abort,
        on_usage: &OnUsage,
    ) -> Result<Translation> {
        signal.check()?;
        let length = utf16::len(text);
        if length > MAX_INPUT {
            return Err(failed("Translation input exceeds one million characters"));
        }
        let unchanged = |language: String| Translation {
            text: text.to_owned(),
            language,
        };
        if trim(text).is_empty() {
            return Ok(unchanged(UNKNOWN.to_owned()));
        }
        let key = (target.to_owned(), text.to_owned());
        if let Some(known) = lock(&self.cache).get(&key) {
            return Ok(known.clone());
        }
        let document = TranslationDocument::new(text)?;
        if document.texts.is_empty() {
            return Ok(unchanged(UNKNOWN.to_owned()));
        }
        let mut translated = Vec::with_capacity(document.texts.len());
        let mut language = UNKNOWN.to_owned();
        let mut is_all_english = true;
        let mut rest = &document.texts[..];
        while !rest.is_empty() {
            let mut size = 0;
            let fits = rest.iter().take_while(|text| {
                size += utf16::len(text);
                size <= MAX_BATCH
            });
            let count = fits.count().max(1);
            let (batch, after) = rest.split_at(count);
            rest = after;
            let reply = self.request(batch, target, signal, on_usage).await?;
            is_all_english &= reply.texts.is_none();
            translated.extend(match reply.texts {
                Some(texts) => texts,
                None => batch.iter().map(|text| text.to_string()).collect(),
            });
            if language == UNKNOWN {
                language = reply.language;
            }
        }
        let result = if is_all_english {
            unchanged(language)
        } else {
            Translation {
                text: document.restore(&translated)?,
                language,
            }
        };
        if length <= MAX_CACHED_TEXT {
            let mut cache = lock(&self.cache);
            if cache.len() >= MAX_CACHED {
                cache.shift_remove_index(0);
            }
            cache.insert(key, result.clone());
        }
        Ok(result)
    }

    async fn request(
        &self,
        texts: &[impl AsRef<str> + Sync],
        target: &str,
        signal: &Abort,
        on_usage: &OnUsage,
    ) -> Result<Batch> {
        let length: usize = texts.iter().map(|text| utf16::len(text.as_ref())).sum();
        let max_tokens = (length as u64 * 2)
            .max(MIN_OUTPUT_TOKENS)
            .min(self.max_output_tokens);
        let mut blocks = vec![format!("# Target language\n\n{target}")];
        for (index, text) in texts.iter().enumerate() {
            blocks.push(markdown_data(
                &format!("Segment {}", index + 1),
                &[],
                text.as_ref(),
            ));
        }
        let tool: ToolSchema = fl_base::json::from_str(&schema!("model/translation_result.json"))?;
        let request = ModelRequest {
            model: self.provider.model().to_owned(),
            system: prompt!("translation.md").into_owned(),
            messages: Arc::new(vec![Message::user(blocks.join("\n\n"))]),
            tools: Arc::new(vec![tool.clone()]),
            tool_choice: Some(ToolChoice::Required),
            max_tokens,
            unforced_max_tokens: Some(self.max_output_tokens.min(max_tokens + THINKING_TOKENS)),
            reasoning: Some(ReasoningEffort::None),
            ..ModelRequest::default()
        };
        let reply = self.ask(request, &tool.name, signal, on_usage).await?;
        let language = detected_language(&reply.source_language)
            .ok_or_else(|| failed("Unknown language of the translated text"))?;
        if target == "en" && reply.all_english {
            if language != "en" {
                return Err(failed("Contradictory English language detection"));
            }
            return Ok(Batch {
                language,
                texts: None,
            });
        }
        if reply.texts.len() != texts.len() {
            return Err(failed("Translation segment count mismatch"));
        }
        let is_omitted = |(translated, text): (&String, &_)| {
            trim(translated).is_empty() && !trim(AsRef::<str>::as_ref(text)).is_empty()
        };
        if reply.texts.iter().zip(texts).any(is_omitted) {
            return Err(failed("Translation omitted a nonempty segment"));
        }
        Ok(Batch {
            language,
            texts: Some(reply.texts),
        })
    }

    /// Sends the request and gives the one tool call that answers it.
    async fn ask(
        &self,
        request: ModelRequest,
        tool: &str,
        signal: &Abort,
        on_usage: &OnUsage,
    ) -> Result<Reply> {
        let started = Instant::now();
        let limited = signal.with_timeout(self.timeout);
        let mut receipt = Receipt {
            usage: Usage::default(),
            is_reported: false,
            is_requested: true,
        };
        let reply = self.read(request, tool, &limited, &mut receipt).await;
        if receipt.is_requested || receipt.is_reported {
            on_usage(TranslationUsage {
                usage: receipt.usage,
                duration_ms: started.elapsed().as_millis() as u64,
                reported: receipt.is_reported,
            });
        }
        signal.check()?;
        if limited.is_aborted() {
            return Err(failed(format!(
                "Translation timed out after {} s. Increase the translation timeout or select a faster model.",
                self.timeout.as_secs_f64()
            )));
        }
        reply?.ok_or_else(|| failed("Translation was incomplete"))
    }

    async fn read(
        &self,
        request: ModelRequest,
        tool: &str,
        signal: &Abort,
        receipt: &mut Receipt,
    ) -> Result<Option<Reply>> {
        let mut stream = self.provider.stream(request, signal.clone(), None);
        let mut reply = None;
        let mut is_complete = false;
        while let Some(event) = stream.next().await {
            let event = event?;
            signal.check()?;
            match event {
                ModelEvent::ToolCall { name, args, .. } => {
                    if name != tool || reply.is_some() {
                        return Err(failed("Unexpected translation tool call"));
                    }
                    let parsed: Reply = fl_base::json::from_value(args)?;
                    reply = Some(parsed);
                }
                ModelEvent::Usage { usage, .. } => {
                    receipt.is_reported = true;
                    receipt.usage = receipt.usage.add(&usage);
                }
                ModelEvent::Response { response } => {
                    receipt.is_requested = response.requested != Some(false);
                }
                ModelEvent::Done { reason, .. } => is_complete = reason != StopReason::MaxTokens,
                _ => {}
            }
        }
        Ok(reply.filter(|_| is_complete))
    }
}

struct Receipt {
    usage: Usage,
    is_reported: bool,
    is_requested: bool,
}

impl Translator for TranslationClient {
    fn model(&self) -> &str {
        self.provider.model()
    }

    fn translate<'a>(
        &'a self,
        text: &'a str,
        target: &'a str,
        signal: Abort,
        on_usage: OnUsage,
    ) -> BoxFuture<'a, Result<Translation>> {
        Box::pin(async move { self.translate_text(text, target, &signal, &on_usage).await })
    }
}
