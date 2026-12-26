//! Identifier terms: how code and queries are split into searchable words.

use rustc_hash::FxHashSet;

/// Query words too common to rank by, sorted.
pub const STOPWORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "do", "does", "for", "from", "has", "have",
    "how", "if", "in", "is", "it", "not", "of", "on", "or", "the", "to", "was", "what", "when",
    "where", "which", "who", "why", "with",
];

/// Whether a lowercase word is in [`STOPWORDS`].
pub fn is_stopword(word: &str) -> bool {
    STOPWORDS.binary_search(&word).is_ok()
}

/// The lowercased identifier, followed by its camelCase or snake_case parts when it has two or more.
pub fn split_identifier(token: &str) -> Vec<String> {
    let mut out = Vec::new();
    split_identifier_into(token, &mut out);
    out
}

/// Identifier terms of every ASCII word in `text`, in order.
pub fn tokenize_identifier_terms(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        if word.len() >= 2 {
            split_identifier_into(word, &mut out);
        }
    }
    out
}

pub(crate) fn split_identifier_into(token: &str, out: &mut Vec<String>) {
    let lower = token.to_lowercase();
    if lower.encode_utf16().count() < 2 {
        return;
    }
    let mut parts: Vec<String> = Vec::new();
    if token.contains('_') || token.contains('-') {
        let mut part = String::new();
        for ch in lower.chars() {
            if ch == '_' || ch == '-' {
                if part.encode_utf16().count() >= 2 {
                    parts.push(std::mem::take(&mut part));
                } else {
                    part.clear();
                }
            } else {
                part.push(ch);
            }
        }
        if part.encode_utf16().count() >= 2 {
            parts.push(part);
        }
    } else if token.is_ascii() {
        let bytes = token.as_bytes();
        let mut start = 0usize;
        for i in 0..bytes.len() {
            let b = bytes[i];
            if b.is_ascii_uppercase() && i > start {
                let prev = bytes[i - 1];
                let prev_ok = prev.is_ascii_lowercase() || prev.is_ascii_digit();
                let next_ok = i + 1 < bytes.len() && bytes[i + 1].is_ascii_lowercase();
                if prev_ok || next_ok {
                    if i - start >= 2 {
                        parts.push(token[start..i].to_ascii_lowercase());
                    }
                    start = i;
                }
            }
        }
        if bytes.len() - start >= 2 {
            parts.push(token[start..].to_ascii_lowercase());
        }
    } else {
        let chars: Vec<char> = token.chars().collect();
        let mut start = 0usize;
        for i in 1..chars.len() {
            if chars[i].is_uppercase() {
                let prev = chars[i - 1];
                let prev_ok = prev.is_lowercase() || prev.is_numeric();
                let next_ok = i + 1 < chars.len() && chars[i + 1].is_lowercase();
                if prev_ok || next_ok {
                    if i - start >= 2 {
                        let piece: String = chars[start..i].iter().collect();
                        parts.push(piece.to_lowercase());
                    }
                    start = i;
                }
            }
        }
        if chars.len() - start >= 2 {
            let piece: String = chars[start..].iter().collect();
            parts.push(piece.to_lowercase());
        }
    }
    out.push(lower);
    if parts.len() >= 2 {
        out.extend(parts);
    }
}

/// Identifier terms of a file name and its parent folder.
pub fn file_stem_tokens(file_path: &str) -> FxHashSet<String> {
    let normalized = file_path.replace('\\', "/");
    let segments: Vec<&str> = normalized.split('/').collect();
    let file = segments.last().copied().unwrap_or("");
    let stem = match file.rfind('.') {
        Some(dot) if dot > 0 => &file[..dot],
        _ => file,
    };
    let parent = if segments.len() >= 2 {
        segments[segments.len() - 2]
    } else {
        ""
    };
    let mut tmp = Vec::new();
    let mut out = FxHashSet::default();
    split_identifier_into(stem, &mut tmp);
    for tok in tmp.drain(..) {
        out.insert(tok);
    }
    if !parent.is_empty() && parent != "." && parent != ".." {
        split_identifier_into(parent, &mut tmp);
        for tok in tmp.drain(..) {
            out.insert(tok);
        }
    }
    out
}
