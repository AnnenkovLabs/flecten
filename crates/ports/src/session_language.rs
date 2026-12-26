//! The translation between the user and the model.

use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Result};
use fl_events::{Message, Usage, UsagePrice};

use crate::PromptTextPart;

/// Receipt of one translation.
#[derive(Debug, Clone, PartialEq)]
pub struct TranslationUsage {
    pub usage: Usage,
    pub duration_ms: u64,
    /// False when the provider gave no receipt.
    pub reported: bool,
}

/// A translated text with the language it was in, `und` when that is unclear.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Translation {
    pub text: String,
    pub language: String,
}

/// Translates between the user and the model.
pub trait Translator: Send + Sync {
    /// Model that translates.
    fn model(&self) -> &str;

    /// Translates text and keeps code, paths and Markdown as they are. `on_usage` hears of every
    /// request; a cached text has none.
    fn translate<'a>(
        &'a self,
        text: &'a str,
        target: &'a str,
        signal: Abort,
        on_usage: Arc<dyn Fn(TranslationUsage) + Send + Sync>,
    ) -> BoxFuture<'a, Result<Translation>>;
}

/// The translation of one run. Runs that go on at the same time never change each other's language.
pub trait RunLanguage: Send + Sync {
    /// Language the user reads.
    fn language(&self) -> String;

    /// Text of the user in the language of the model.
    fn input<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<String>>;

    /// Text of the model in the language of the user; `signal` ends only this translation.
    fn output<'a>(&'a self, text: &'a str, signal: Abort) -> BoxFuture<'a, Result<String>>;

    /// `output`, or the text itself when it cannot be translated. Fails only when the run stops.
    fn display<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<String>>;

    /// Keeps a translation that was made in pieces, so `output` gives it back.
    fn remember(&self, text: &str, display: &str);
}

/// The model works in English and the user reads another language.
#[derive(Clone)]
pub struct LanguageOptions {
    pub client: Arc<dyn Translator>,
    /// Language of the user.
    pub language: String,
    pub price: UsagePrice,
    pub provider_id: String,
}

/// A system prompt in the language of the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslatedSystem {
    pub text: String,
    /// The blocks of `text`: those that stay the same first.
    pub parts: Vec<PromptTextPart>,
}

/// The translation of one run with the steps that come before its first request.
pub trait SessionLanguage: RunLanguage {
    /// Brings the history and the message into the language of the model and settles the language of
    /// the user. `input` is `prompt` with what the harness put around it; the answer is its
    /// translation. `resumed` keeps the language of the last message.
    fn prepare<'a>(
        &'a self,
        prompt: &'a str,
        input: &'a str,
        history: &'a mut Vec<Message>,
        resumed: bool,
    ) -> BoxFuture<'a, Result<String>>;

    /// Translates the instructions. Without parts the whole text is one.
    fn system<'a>(
        &'a self,
        system: &'a str,
        parts: Option<&'a [PromptTextPart]>,
    ) -> BoxFuture<'a, Result<TranslatedSystem>>;

    /// The same translation for the loop.
    fn for_run(self: Arc<Self>) -> Arc<dyn RunLanguage>;
}

/// What the translation of one run starts with.
pub struct LanguageStart {
    pub options: LanguageOptions,
    pub signal: Abort,
    pub on_usage: Arc<dyn Fn(TranslationUsage) + Send + Sync>,
    /// Told once, when the first answer could not be translated; the run goes on in English.
    pub on_failure: Arc<dyn Fn() + Send + Sync>,
}

/// Starts the translation of a run.
pub type StartLanguage = Arc<dyn Fn(LanguageStart) -> Arc<dyn SessionLanguage> + Send + Sync>;
