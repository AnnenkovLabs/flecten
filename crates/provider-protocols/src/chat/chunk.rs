//! The chunks of a streamed chat completion. A field of a wrong type makes the whole chunk invalid,
//! and unknown fields are ignored.

use fl_events::usage::Usage;
use fl_proto::check::some;
use serde::{Deserialize, Deserializer, de};
use serde_json::Value;

use crate::fields::whole;

fn token_count<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u64>, D::Error> {
    match Value::deserialize(deserializer)? {
        Value::Null => Ok(None),
        value => whole(&value)
            .map(Some)
            .ok_or_else(|| de::Error::custom("expected a whole number")),
    }
}

#[derive(Deserialize)]
pub(super) struct Chunk {
    pub choices: Option<Vec<Choice>>,
    pub usage: Option<ChunkUsage>,
    pub error: Option<Value>,
}

#[derive(Deserialize)]
pub(super) struct Choice {
    pub delta: Option<Delta>,
    pub finish_reason: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct Delta {
    pub content: Option<Content>,
    pub reasoning_content: Option<String>,
    pub reasoning: Option<String>,
    pub reasoning_text: Option<String>,
    pub reasoning_details: Option<Vec<Value>>,
    pub refusal: Option<String>,
    pub function_call: Option<Function>,
    pub tool_calls: Option<Vec<CallPiece>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Content {
    Text(String),
    Parts(Vec<TextPart>),
}

#[derive(Deserialize)]
pub(super) struct TextPart {
    /// Parts of other kinds, such as thinking, carry no text of their own.
    #[serde(default)]
    text: String,
}

impl Content {
    pub fn into_text(self) -> String {
        match self {
            Content::Text(text) => text,
            Content::Parts(parts) => parts.into_iter().map(|part| part.text).collect(),
        }
    }
}

#[derive(Default, Deserialize)]
pub(super) struct Function {
    pub name: Option<String>,
    pub arguments: Option<String>,
}

impl Function {
    pub fn filled_name(&self) -> Option<&str> {
        self.name.as_deref().filter(|name| !name.is_empty())
    }

    pub fn filled_arguments(&self) -> Option<&str> {
        self.arguments.as_deref().filter(|piece| !piece.is_empty())
    }
}

#[derive(Deserialize)]
enum CallType {
    #[serde(rename = "function", alias = "")]
    Function,
}

#[derive(Deserialize)]
pub(super) struct CallPiece {
    #[serde(default, deserialize_with = "token_count")]
    pub index: Option<u64>,
    pub id: Option<String>,
    #[serde(rename = "type")]
    _kind: Option<CallType>,
    #[serde(default, deserialize_with = "some")]
    pub extra_content: Option<Value>,
    pub function: Option<Function>,
}

#[derive(Deserialize)]
struct OutputDetails {
    #[serde(default, deserialize_with = "token_count")]
    reasoning_tokens: Option<u64>,
}

#[derive(Deserialize)]
struct PromptDetails {
    #[serde(default, deserialize_with = "token_count")]
    cached_tokens: Option<u64>,
    #[serde(default, deserialize_with = "token_count")]
    cache_write_tokens: Option<u64>,
}

#[derive(Deserialize)]
pub(super) struct ChunkUsage {
    #[serde(default, deserialize_with = "token_count")]
    prompt_tokens: Option<u64>,
    #[serde(default, deserialize_with = "token_count")]
    completion_tokens: Option<u64>,
    #[serde(default, deserialize_with = "token_count")]
    input_tokens: Option<u64>,
    #[serde(default, deserialize_with = "token_count")]
    output_tokens: Option<u64>,
    completion_tokens_details: Option<OutputDetails>,
    output_tokens_details: Option<OutputDetails>,
    prompt_tokens_details: Option<PromptDetails>,
    #[serde(default, deserialize_with = "token_count")]
    prompt_cache_hit_tokens: Option<u64>,
    #[serde(default, deserialize_with = "token_count")]
    cache_creation_input_tokens: Option<u64>,
}

impl ChunkUsage {
    /// The counts, once both sides of the request are in them.
    pub fn read(&self) -> Option<Usage> {
        let input = self.prompt_tokens.or(self.input_tokens)?;
        let output = self.completion_tokens.or(self.output_tokens)?;
        let prompt = self.prompt_tokens_details.as_ref();
        let reasoning =
            |details: &Option<OutputDetails>| details.as_ref().and_then(|d| d.reasoning_tokens);
        let filled = |count: Option<u64>| count.filter(|count| *count > 0);
        Some(Usage {
            input,
            output,
            cached: prompt
                .and_then(|details| details.cached_tokens)
                .or(self.prompt_cache_hit_tokens)
                .unwrap_or(0),
            reasoning: reasoning(&self.completion_tokens_details)
                .or_else(|| reasoning(&self.output_tokens_details)),
            cache_write: filled(self.cache_creation_input_tokens)
                .or_else(|| filled(prompt.and_then(|details| details.cache_write_tokens))),
        })
    }
}
