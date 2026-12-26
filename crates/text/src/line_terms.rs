//! Counts the query terms of one line for BM25.

use rustc_hash::FxHashMap;

use crate::identifier::split_identifier_into;

#[inline]
pub(super) fn tokenize_line_ascii(
    line: &str,
    term_map: &FxHashMap<&str, usize>,
    line_tf: &mut [u32],
    lower_buf: &mut Vec<u8>,
) -> usize {
    let bytes = line.as_bytes();
    let n = bytes.len();
    let mut total_tokens = 0usize;
    let mut parts: Vec<(usize, usize)> = Vec::new();
    let mut i = 0usize;

    let mut count = |term: &[u8]| {
        if let Ok(term) = std::str::from_utf8(term)
            && let Some(&idx) = term_map.get(term)
        {
            line_tf[idx] += 1;
        }
    };

    while i < n {
        let b = bytes[i];
        if !(b.is_ascii_alphanumeric() || b == b'_') {
            i += 1;
            continue;
        }
        let start = i;
        let mut has_sep = b == b'_';
        i += 1;
        while i < n {
            let c = bytes[i];
            if c.is_ascii_alphanumeric() {
                i += 1;
            } else if c == b'_' || (c == b'-' && i + 1 < n && bytes[i + 1].is_ascii_alphanumeric())
            {
                has_sep = true;
                i += 1;
            } else {
                break;
            }
        }
        let tok = &bytes[start..i];
        if tok.len() < 2 {
            continue;
        }
        lower_buf.clear();
        lower_buf.extend(tok.iter().map(u8::to_ascii_lowercase));
        total_tokens += 1;
        count(lower_buf);

        parts.clear();
        let mut p_start = 0usize;
        let mut cut = |end: usize, next: usize| {
            if end - p_start >= 2 {
                parts.push((p_start, end));
            }
            p_start = next;
        };
        for (j, &c) in tok.iter().enumerate() {
            if has_sep {
                if c == b'_' || c == b'-' {
                    cut(j, j + 1);
                }
            } else if j > 0 && c.is_ascii_uppercase() {
                let prev = tok[j - 1];
                let next_lower = tok.get(j + 1).is_some_and(u8::is_ascii_lowercase);
                if prev.is_ascii_lowercase() || prev.is_ascii_digit() || next_lower {
                    cut(j, j);
                }
            }
        }
        cut(tok.len(), tok.len());
        if parts.len() >= 2 {
            total_tokens += parts.len();
            for &(from, to) in &parts {
                count(&lower_buf[from..to]);
            }
        }
    }

    total_tokens
}

pub(super) fn tokenize_line_unicode(
    line: &str,
    term_map: &FxHashMap<&str, usize>,
    line_tf: &mut [u32],
    parts_buf: &mut Vec<String>,
) -> usize {
    let mut total_tokens = 0usize;
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let n = chars.len();
    let mut i = 0usize;

    while i < n {
        let (byte_start, ch) = chars[i];
        if !(ch.is_alphanumeric() || ch == '_') {
            i += 1;
            continue;
        }
        i += 1;
        while i < n {
            let c = chars[i].1;
            if c.is_alphanumeric()
                || c == '_'
                || (c == '-' && i + 1 < n && chars[i + 1].1.is_alphanumeric())
            {
                i += 1;
            } else {
                break;
            }
        }
        let byte_end = if i < n { chars[i].0 } else { line.len() };
        let tok = &line[byte_start..byte_end];
        parts_buf.clear();
        split_identifier_into(tok, parts_buf);
        for piece in parts_buf.iter() {
            total_tokens += 1;
            if let Some(&idx) = term_map.get(piece.as_str()) {
                line_tf[idx] += 1;
            }
        }
    }

    total_tokens
}
