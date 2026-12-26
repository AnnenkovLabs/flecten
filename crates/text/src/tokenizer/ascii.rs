//! Estimate for pure ASCII text in one pass.

use super::chars::*;
use super::*;

/// Single-pass ASCII estimator: counts character classes, mode flags, and base64 runs in one scan.
/// Returns `None` as soon as a non-ASCII byte is seen so the UTF-8 path handles it.
pub(super) fn estimate_ascii_single_pass(
    bytes: &[u8],
    inv_cpt: &[f64; 8],
) -> Option<TokenEstimate> {
    let mut n_newline = 0u32;
    let mut n_ws = 0u32;
    let mut n_digit = 0u32;
    let mut n_letter = 0u32;
    let mut n_punct = 0u32;
    let mut n_other = 0u32;

    let mut structural = 0usize;
    let mut code_punct = 0usize;

    // Inline base64 span tracker (only applied if detected mode turns out to be Prose).
    let mut b64_digits = 0u32;
    let mut b64_letters = 0u32;
    let mut b64_punct = 0u32;
    let mut run_len = 0u32;
    let mut run_digits = 0u32;
    let mut run_letters = 0u32;
    let mut run_punct = 0u32;
    let mut run_flags = 0u8; // 1=upper, 2=lower, 4=digit, 8=symbol

    for &b in bytes {
        if b >= 0x80 {
            return None;
        }
        let kind = ASCII_KIND[b as usize];
        let flags = ASCII_MODE_FLAGS[b as usize];
        structural += (flags & F_STRUCTURAL) as usize;
        code_punct += (flags >> 1) as usize;

        match kind {
            K_LOWER => {
                n_letter += 1;
                run_len += 1;
                run_letters += 1;
                run_flags |= 2;
            }
            K_UPPER => {
                n_letter += 1;
                run_len += 1;
                run_letters += 1;
                run_flags |= 1;
            }
            K_DIGIT => {
                n_digit += 1;
                run_len += 1;
                run_digits += 1;
                run_flags |= 4;
            }
            K_B64_PUNCT => {
                n_punct += 1;
                run_len += 1;
                run_punct += 1;
                run_flags |= 8;
            }
            _ => {
                if run_len >= 40 && ((run_flags & 7) == 7 || (run_flags & 8) != 0) {
                    b64_digits += run_digits;
                    b64_letters += run_letters;
                    b64_punct += run_punct;
                }
                run_len = 0;
                run_digits = 0;
                run_letters = 0;
                run_punct = 0;
                run_flags = 0;
                match kind {
                    K_WS => n_ws += 1,
                    K_NEWLINE => n_newline += 1,
                    K_PUNCT => n_punct += 1,
                    _ => n_other += 1,
                }
            }
        }
    }
    if run_len >= 40 && ((run_flags & 7) == 7 || (run_flags & 8) != 0) {
        b64_digits += run_digits;
        b64_letters += run_letters;
        b64_punct += run_punct;
    }

    // Trim ASCII whitespace ends in O(1) to determine content mode.
    let mut start = 0usize;
    let mut end = bytes.len();
    while start < end && matches!(bytes[start], b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C) {
        start += 1;
    }
    while end > start && matches!(bytes[end - 1], b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C) {
        end -= 1;
    }
    let trimmed = &bytes[start..end];
    let mode = if trimmed.is_empty() {
        ContentMode::Prose
    } else {
        let first = trimmed[0];
        let last = trimmed[trimmed.len() - 1];
        if (first == b'{' || first == b'[') && (last == b'}' || last == b']') {
            ContentMode::Json
        } else {
            let len_f = trimmed.len() as f64;
            if structural as f64 / len_f > 0.18 {
                ContentMode::Json
            } else if code_punct as f64 / len_f > 0.08 {
                ContentMode::Code
            } else {
                ContentMode::Prose
            }
        }
    };

    let mut counts = [0u32; 8];
    counts[CLS_WHITESPACE] = n_ws;
    match mode {
        ContentMode::Prose => {
            counts[CLS_BASE64] = b64_digits + b64_letters + b64_punct;
            counts[CLS_DIGITS] = n_digit - b64_digits;
            counts[CLS_LATIN] = (n_letter - b64_letters) + n_other;
            counts[CLS_CODE] = n_punct - b64_punct;
        }
        ContentMode::Code => {
            counts[CLS_CODE] = n_digit + n_letter + n_punct;
            counts[CLS_LATIN] = n_other;
        }
        ContentMode::Json => {
            counts[CLS_JSON] = n_digit + n_letter + n_punct;
            counts[CLS_LATIN] = n_other;
        }
    }

    let mut tokens =
        n_newline as f64 * NEWLINE_TOKENS + counts[CLS_WHITESPACE] as f64 * inv_cpt[CLS_WHITESPACE];
    let mut class_count = 0u32;
    for cls in 0..7 {
        let c = counts[cls];
        if c > 0 {
            class_count += 1;
            tokens += c as f64 * inv_cpt[cls];
        }
    }

    Some(TokenEstimate {
        tokens: tokens.ceil() as u64,
        confidence: confidence_for(bytes.len(), class_count, mode),
    })
}
