//! Token count estimate by character class, without a model vocabulary.

mod ascii;
mod chars;
mod unicode;

const BASE_CHARS_PER_TOKEN: f64 = 4.0;
const EMOJI_TOKENS: f64 = 2.5;
const NEWLINE_TOKENS: f64 = 1.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ContentMode {
    Prose,
    Code,
    Json,
}

const CLS_LATIN: usize = 0;
const CLS_CYRILLIC: usize = 1;
const CLS_CJK: usize = 2;
const CLS_CODE: usize = 3;
const CLS_JSON: usize = 4;
const CLS_BASE64: usize = 5;
const CLS_DIGITS: usize = 6;
const CLS_WHITESPACE: usize = 7;

const CHARS_PER_TOKEN: [f64; 8] = [
    4.0, // latin
    2.4, // cyrillic
    1.5, // cjk
    3.0, // code
    2.3, // json
    1.5, // base64
    3.0, // digits
    4.0, // whitespace
];

/// Estimated token count and how much to trust it (0.4 to 0.95, 1 for empty text).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TokenEstimate {
    pub tokens: u64,
    pub confidence: f64,
}

#[inline]
fn confidence_for(utf16_len: usize, class_count: u32, mode: ContentMode) -> f64 {
    let length_factor = 1.0_f64.min(utf16_len as f64 / 200.0);
    let mut confidence = 0.55 + 0.35 * length_factor;
    if class_count >= 3 {
        confidence -= 0.05;
    }
    if matches!(mode, ContentMode::Json | ContentMode::Code) {
        confidence += 0.03;
    }
    if utf16_len < 20 {
        confidence -= 0.1;
    }
    let clamped = confidence.clamp(0.4, 0.95);
    (clamped * 100.0 + 0.5).floor() / 100.0
}

/// Estimates the tokens of `text` for a model that averages `chars_per_token` on Latin prose.
pub fn estimate_tokens(text: &str, chars_per_token: f64) -> TokenEstimate {
    if text.is_empty() {
        return TokenEstimate {
            tokens: 0,
            confidence: 1.0,
        };
    }
    let scale = if chars_per_token > 0.0 {
        chars_per_token / BASE_CHARS_PER_TOKEN
    } else {
        1.0
    };
    let inv_cpt = CHARS_PER_TOKEN.map(|cpt| 1.0 / (cpt * scale));
    ascii::estimate_ascii_single_pass(text.as_bytes(), &inv_cpt)
        .unwrap_or_else(|| unicode::estimate_utf8(text, chars_per_token, &inv_cpt))
}
