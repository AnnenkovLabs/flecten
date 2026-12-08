use std::cell::RefCell;
use std::ffi::c_char;
use std::ptr;

use napi::bindgen_prelude::*;
use napi::sys;
use napi_derive::napi;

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

// Byte classification tags for single-pass ASCII scanning.
const K_OTHER: u8 = 0;
const K_NEWLINE: u8 = 1;
const K_WS: u8 = 2;
const K_DIGIT: u8 = 3;
const K_UPPER: u8 = 4;
const K_LOWER: u8 = 5;
const K_B64_PUNCT: u8 = 6; // '+', '/', '='
const K_PUNCT: u8 = 7;

// Mode-detection bitflags per ASCII byte.
const F_STRUCTURAL: u8 = 1;
const F_CODE_PUNCT: u8 = 2;

const ASCII_KIND: [u8; 128] = {
    let mut table = [K_OTHER; 128];
    let mut c = 0usize;
    while c < 128 {
        table[c] = if c == 10 {
            K_NEWLINE
        } else if c == 32 || c == 9 || c == 11 || c == 12 || c == 13 {
            K_WS
        } else if c >= 48 && c <= 57 {
            K_DIGIT
        } else if c >= 65 && c <= 90 {
            K_UPPER
        } else if c >= 97 && c <= 122 {
            K_LOWER
        } else if c == 43 || c == 47 || c == 61 {
            K_B64_PUNCT
        } else if (c >= 33 && c <= 47)
            || (c >= 58 && c <= 64)
            || (c >= 91 && c <= 96)
            || (c >= 123 && c <= 126)
        {
            K_PUNCT
        } else {
            K_OTHER
        };
        c += 1;
    }
    table
};

const ASCII_MODE_FLAGS: [u8; 128] = {
    let mut table = [0u8; 128];
    let mut c = 0usize;
    while c < 128 {
        let b = c as u8;
        let s = matches!(b, b'{' | b'}' | b'[' | b']' | b'"' | b':' | b',');
        let p = matches!(
            b,
            b';' | b'='
                | b'('
                | b')'
                | b'<'
                | b'>'
                | b'#'
                | b'/'
                | b'*'
                | b'+'
                | b'-'
                | b'_'
                | b'&'
                | b'|'
                | b'!'
                | b'?'
                | b'.'
                | b'\\'
                | b':'
        );
        table[c] = (if s { F_STRUCTURAL } else { 0 }) | (if p { F_CODE_PUNCT } else { 0 });
        c += 1;
    }
    table
};

// Reusable thread-local scratch buffer avoids per-call Vec allocation and double N-API length queries.
thread_local! {
    static UTF8_SCRATCH: RefCell<Vec<u8>> = RefCell::new(vec![0u8; 64 * 1024]);
}

#[napi(object)]
pub struct TokenEstimateOut {
    pub tokens: f64,
    pub confidence: f64,
}

/// Copies a JS string into `buf` using one N-API call whenever it fits in the scratch capacity.
unsafe fn read_js_string_into<'a>(
    env: sys::napi_env,
    raw: sys::napi_value,
    buf: &'a mut Vec<u8>,
) -> Result<&'a [u8]> {
    if buf.len() < 1024 {
        buf.resize(64 * 1024, 0);
    }
    let cap = buf.len();
    let mut written: usize = 0;
    let status = unsafe {
        sys::napi_get_value_string_utf8(
            env,
            raw,
            buf.as_mut_ptr() as *mut c_char,
            cap,
            &mut written,
        )
    };
    if status != sys::Status::napi_ok {
        return Err(Error::from_status(Status::from(status)));
    }
    if written < cap - 1 {
        return Ok(&buf[..written]);
    }
    // String filled the scratch buffer; query exact byte length once and grow.
    let mut full_len: usize = 0;
    let len_status = unsafe {
        sys::napi_get_value_string_utf8(env, raw, ptr::null_mut(), 0, &mut full_len)
    };
    if len_status != sys::Status::napi_ok {
        return Err(Error::from_status(Status::from(len_status)));
    }
    if full_len <= written {
        return Ok(&buf[..written]);
    }
    buf.resize(full_len + 1, 0);
    let mut actual: usize = 0;
    let read_status = unsafe {
        sys::napi_get_value_string_utf8(
            env,
            raw,
            buf.as_mut_ptr() as *mut c_char,
            buf.len(),
            &mut actual,
        )
    };
    if read_status != sys::Status::napi_ok {
        return Err(Error::from_status(Status::from(read_status)));
    }
    Ok(&buf[..actual])
}

#[inline]
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a >= b {
        a
    } else {
        b
    }
}

#[inline]
fn is_js_trim_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{FEFF}'
}

#[inline]
fn is_whitespace(code: u32) -> bool {
    matches!(
        code,
        32 | 9
            | 11
            | 12
            | 13
            | 0x00A0
            | 0x1680
            | 0x2000..=0x200A
            | 0x2028
            | 0x2029
            | 0x202F
            | 0x205F
            | 0x3000
    )
}

#[inline]
fn is_cyrillic(code: u32) -> bool {
    (0x0400..=0x052F).contains(&code)
        || (0x1C80..=0x1C8F).contains(&code)
        || (0x2DE0..=0x2DFF).contains(&code)
        || (0xA640..=0xA69F).contains(&code)
}

#[inline]
fn is_cjk(code: u32) -> bool {
    (0x1100..=0x11FF).contains(&code)
        || (0x2E80..=0x2FFF).contains(&code)
        || (0x3040..=0x30FF).contains(&code)
        || (0x3400..=0x4DBF).contains(&code)
        || (0x4E00..=0x9FFF).contains(&code)
        || (0xAC00..=0xD7AF).contains(&code)
        || (0xF900..=0xFAFF).contains(&code)
        || (0x20000..=0x3FFFF).contains(&code)
}

#[inline]
fn is_emoji(code: u32) -> bool {
    (0x1F000..=0x1F2FF).contains(&code)
        || (0x1F300..=0x1FAFF).contains(&code)
        || (0x2600..=0x27BF).contains(&code)
        || (0x2B00..=0x2BFF).contains(&code)
}

#[inline]
fn is_emoji_joiner(code: u32) -> bool {
    code == 0xFE0F || code == 0x200D || code == 0x20E3 || (0x1F3FB..=0x1F3FF).contains(&code)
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

/// Single-pass ASCII estimator: counts character classes, mode flags, and base64 runs in one scan.
/// Returns `None` as soon as a non-ASCII byte is seen so the UTF-8 path handles it.
fn estimate_ascii_single_pass(bytes: &[u8], inv_cpt: &[f64; 8]) -> Option<TokenEstimateOut> {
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

    let mut tokens = n_newline as f64 * NEWLINE_TOKENS + counts[CLS_WHITESPACE] as f64 * inv_cpt[CLS_WHITESPACE];
    let mut class_count = 0u32;
    for cls in 0..7 {
        let c = counts[cls];
        if c > 0 {
            class_count += 1;
            tokens += c as f64 * inv_cpt[cls];
        }
    }

    Some(TokenEstimateOut {
        tokens: tokens.ceil(),
        confidence: confidence_for(bytes.len(), class_count, mode),
    })
}

fn detect_mode_utf8(text: &str) -> ContentMode {
    let trimmed = text.trim_matches(is_js_trim_space);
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
        let kind = if code < 128 { ASCII_KIND[code as usize] } else { K_OTHER };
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
    if let Some(s) = start {
        if utf16_idx - s >= 40 && ((flags & 7) == 7 || (flags & 8) != 0) {
            spans.push((s, utf16_idx));
        }
    }
    spans
}

fn estimate_utf8(text: &str, chars_per_token: f64, inv_cpt: &[f64; 8]) -> TokenEstimateOut {
    let mode = detect_mode_utf8(text);
    let spans = if mode == ContentMode::Prose {
        collect_base64_spans_utf8(text)
    } else {
        Vec::new()
    };
    let has_spans = !spans.is_empty();
    let mut span_idx = 0usize;
    let emoji_inc = EMOJI_TOKENS * (BASE_CHARS_PER_TOKEN / js_max(1.0, chars_per_token));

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

    TokenEstimateOut {
        tokens: tokens.ceil(),
        confidence: confidence_for(utf16_idx, class_count, mode),
    }
}

#[napi(js_name = "estimateTokens")]
pub fn estimate_tokens(
    env: Env,
    text: Unknown,
    chars_per_token: f64,
) -> Result<TokenEstimateOut> {
    let scale = if chars_per_token > 0.0 {
        chars_per_token / BASE_CHARS_PER_TOKEN
    } else {
        1.0
    };
    let inv_cpt: [f64; 8] = [
        1.0 / (CHARS_PER_TOKEN[0] * scale),
        1.0 / (CHARS_PER_TOKEN[1] * scale),
        1.0 / (CHARS_PER_TOKEN[2] * scale),
        1.0 / (CHARS_PER_TOKEN[3] * scale),
        1.0 / (CHARS_PER_TOKEN[4] * scale),
        1.0 / (CHARS_PER_TOKEN[5] * scale),
        1.0 / (CHARS_PER_TOKEN[6] * scale),
        1.0 / (CHARS_PER_TOKEN[7] * scale),
    ];

    UTF8_SCRATCH.with(|cell| {
        let mut buf = cell.borrow_mut();
        // SAFETY: `text` is a valid JS string passed from `src/context/tokenizer.ts`.
        let bytes = unsafe { read_js_string_into(env.raw(), text.raw(), &mut buf)? };
        if bytes.is_empty() {
            return Ok(TokenEstimateOut {
                tokens: 0.0,
                confidence: 1.0,
            });
        }
        if let Some(out) = estimate_ascii_single_pass(bytes, &inv_cpt) {
            return Ok(out);
        }
        // SAFETY: `napi_get_value_string_utf8` always produces valid UTF-8.
        let utf8 = unsafe { std::str::from_utf8_unchecked(bytes) };
        Ok(estimate_utf8(utf8, chars_per_token, &inv_cpt))
    })
}
