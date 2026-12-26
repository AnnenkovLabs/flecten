//! Estimate for text with non-ASCII characters.

use super::chars::*;
use super::*;

fn detect_mode_utf8(text: &str) -> ContentMode {
    let trimmed = crate::js::trim(text);
    if trimmed.is_empty() {
        return ContentMode::Prose;
    }
    let bytes = trimmed.as_bytes();
    let first = bytes[0];
    let last = bytes[bytes.len() - 1];
    if (first == b'{' || first == b'[') && (last == b'}' || last == b']') {
        return ContentMode::Json;
    }
    let mut structural = 0usize;
    let mut code_punct = 0usize;
    let mut utf16_len = 0usize;
    for ch in trimmed.chars() {
        utf16_len += ch.len_utf16();
        let cp = ch as u32;
        if cp < 128 {
            let flags = ASCII_MODE_FLAGS[cp as usize];
            structural += (flags & F_STRUCTURAL) as usize;
            code_punct += (flags >> 1) as usize;
        }
    }
    let len_f = utf16_len as f64;
    if structural as f64 / len_f > 0.18 {
        return ContentMode::Json;
    }
    if code_punct as f64 / len_f > 0.08 {
        return ContentMode::Code;
    }
    ContentMode::Prose
}

fn collect_base64_spans_utf8(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start: Option<usize> = None;
    let mut flags = 0u8;
    let mut utf16_idx = 0usize;

    for ch in text.chars() {
        let code = ch as u32;
        let kind = if code < 128 {
            ASCII_KIND[code as usize]
        } else {
            K_OTHER
        };
        let is_b64 = matches!(kind, K_UPPER | K_LOWER | K_DIGIT | K_B64_PUNCT);
        if !is_b64 {
            if let Some(s) = start {
                if utf16_idx - s >= 40 && ((flags & 7) == 7 || (flags & 8) != 0) {
                    spans.push((s, utf16_idx));
                }
                start = None;
                flags = 0;
            }
            utf16_idx += ch.len_utf16();
            continue;
        }
        if start.is_none() {
            start = Some(utf16_idx);
        }
        flags |= match kind {
            K_UPPER => 1,
            K_LOWER => 2,
            K_DIGIT => 4,
            _ => 8,
        };
        utf16_idx += ch.len_utf16();
    }
    if let Some(s) = start
        && utf16_idx - s >= 40
        && ((flags & 7) == 7 || (flags & 8) != 0)
    {
        spans.push((s, utf16_idx));
    }
    spans
}

pub(super) fn estimate_utf8(text: &str, chars_per_token: f64, inv_cpt: &[f64; 8]) -> TokenEstimate {
    let mode = detect_mode_utf8(text);
    let spans = if mode == ContentMode::Prose {
        collect_base64_spans_utf8(text)
    } else {
        Vec::new()
    };
    let has_spans = !spans.is_empty();
    let mut span_idx = 0usize;
    let emoji_inc = EMOJI_TOKENS * (BASE_CHARS_PER_TOKEN / chars_per_token.max(1.0));

    let digit_cls = match mode {
        ContentMode::Prose => CLS_DIGITS,
        ContentMode::Code => CLS_CODE,
        ContentMode::Json => CLS_JSON,
    };
    let letter_cls = match mode {
        ContentMode::Prose => CLS_LATIN,
        ContentMode::Code => CLS_CODE,
        ContentMode::Json => CLS_JSON,
    };
    let punct_cls = if mode == ContentMode::Json {
        CLS_JSON
    } else {
        CLS_CODE
    };

    let mut counts = [0u32; 8];
    let mut n_newline = 0u32;
    let mut n_emoji = 0u32;
    let mut utf16_idx = 0usize;

    for ch in text.chars() {
        let code = ch as u32;
        let step = ch.len_utf16();
        if has_spans {
            while span_idx < spans.len() && spans[span_idx].1 <= utf16_idx {
                span_idx += 1;
            }
        }
        if is_emoji_joiner(code) {
            utf16_idx += step;
            continue;
        }
        if code == 10 {
            n_newline += 1;
            utf16_idx += step;
            continue;
        }
        if is_whitespace(code) {
            counts[CLS_WHITESPACE] += 1;
            utf16_idx += step;
            continue;
        }
        if is_emoji(code) {
            n_emoji += 1;
            utf16_idx += step;
            continue;
        }
        let cls = if is_cyrillic(code) {
            CLS_CYRILLIC
        } else if is_cjk(code) {
            CLS_CJK
        } else if code >= 0x80 {
            CLS_LATIN
        } else if has_spans
            && span_idx < spans.len()
            && utf16_idx >= spans[span_idx].0
            && utf16_idx < spans[span_idx].1
        {
            CLS_BASE64
        } else {
            match ASCII_KIND[code as usize] {
                K_DIGIT => digit_cls,
                K_UPPER | K_LOWER => letter_cls,
                K_PUNCT | K_B64_PUNCT => punct_cls,
                _ => CLS_LATIN,
            }
        };
        counts[cls] += 1;
        utf16_idx += step;
    }

    let mut tokens = n_newline as f64 * NEWLINE_TOKENS
        + counts[CLS_WHITESPACE] as f64 * inv_cpt[CLS_WHITESPACE]
        + n_emoji as f64 * emoji_inc;
    let mut class_count = 0u32;
    for cls in 0..7 {
        let active = counts[cls] > 0 || (cls == CLS_CJK && n_emoji > 0);
        if active {
            class_count += 1;
        }
        if counts[cls] > 0 {
            tokens += counts[cls] as f64 * inv_cpt[cls];
        }
    }

    TokenEstimate {
        tokens: tokens.ceil() as u64,
        confidence: confidence_for(utf16_idx, class_count, mode),
    }
}
