//! Token estimates of texts and whole histories.

use fl_events::Message;
use fl_events::media::media_tokens;
use fl_text::TokenEstimate;
use serde_json::Value;

use crate::types::TokenProfile;

const ROLE_TOKEN_OVERHEAD: u64 = 4;
const TOOL_CALL_TOKEN_OVERHEAD: u64 = 6;
const TOOL_RESULT_TOKEN_OVERHEAD: u64 = 3;

/// Estimated tokens of `text`.
pub fn estimate_tokens(text: &str, profile: TokenProfile) -> TokenEstimate {
    fl_text::estimate_tokens(text, profile.chars_per_token)
}

#[derive(Default)]
struct Sum {
    tokens: u64,
    weighted: f64,
}

impl Sum {
    fn add(&mut self, tokens: u64, confidence: f64) {
        self.tokens += tokens;
        self.weighted += tokens as f64 * confidence;
    }

    fn fixed(&mut self, tokens: u64) {
        self.add(tokens, 0.9);
    }

    fn text(&mut self, text: &str, profile: TokenProfile) {
        let estimate = estimate_tokens(text, profile);
        self.add(estimate.tokens, estimate.confidence);
    }

    fn value(&mut self, value: &Value, profile: TokenProfile) {
        match value {
            Value::Null => {}
            Value::String(text) => self.text(text, profile),
            other => self.text(&fl_base::json::stringify(other), profile),
        }
    }
}

/// Estimated tokens of a history with the overhead of its structure.
pub fn estimate_messages(messages: &[Message], profile: TokenProfile) -> TokenEstimate {
    let mut sum = Sum::default();
    for message in messages {
        sum.fixed(ROLE_TOKEN_OVERHEAD);
        sum.text(message.content(), profile);
        match message {
            Message::Assistant(turn) => {
                sum.text(&turn.reasoning, profile);
                for call in &turn.tool_calls {
                    sum.fixed(TOOL_CALL_TOKEN_OVERHEAD);
                    sum.text(&call.name, profile);
                    sum.value(&call.args, profile);
                }
                // Replay data mirrors the fields above, so it counts only when they are empty.
                let structured = !turn.content.is_empty()
                    || !turn.reasoning.is_empty()
                    || !turn.tool_calls.is_empty();
                if let Some(data) = turn.provider_data.as_ref().filter(|_| !structured) {
                    sum.value(data, profile);
                }
            }
            Message::Tool(result) => {
                sum.fixed(TOOL_RESULT_TOKEN_OVERHEAD);
                sum.text(&result.name, profile);
            }
            Message::User(turn) => {
                let media: u64 = turn.images.iter().flatten().map(media_tokens).sum();
                sum.fixed(media);
            }
        }
    }
    TokenEstimate {
        tokens: sum.tokens,
        confidence: match sum.tokens {
            0 => 0.9,
            tokens => (sum.weighted / tokens as f64 * 100.0).round() / 100.0,
        },
    }
}
