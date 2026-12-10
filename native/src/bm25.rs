use napi::bindgen_prelude::*;
use napi_derive::napi;
use rustc_hash::{FxHashMap, FxHashSet};

#[napi(object)]
pub struct Bm25Match {
    pub index: u32,
    pub score: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SymbolKind {
    Function,
    Method,
    Class,
    Interface,
    Type,
    Const,
}

#[inline]
fn node_kind_boost(kind: SymbolKind) -> f64 {
    match kind {
        SymbolKind::Function | SymbolKind::Method => 2.0,
        SymbolKind::Class | SymbolKind::Interface => 1.8,
        SymbolKind::Type => 1.6,
        SymbolKind::Const => 1.3,
    }
}

#[inline]
fn is_stopword(s: &str) -> bool {
    matches!(
        s,
        "a" | "an"
            | "and"
            | "are"
            | "as"
            | "at"
            | "be"
            | "by"
            | "do"
            | "does"
            | "for"
            | "from"
            | "has"
            | "have"
            | "how"
            | "if"
            | "in"
            | "is"
            | "it"
            | "not"
            | "of"
            | "on"
            | "or"
            | "the"
            | "to"
            | "was"
            | "what"
            | "when"
            | "where"
            | "which"
            | "who"
            | "why"
            | "with"
    )
}

#[inline]
fn is_control_word(s: &str) -> bool {
    matches!(
        s,
        "if" | "for"
            | "while"
            | "switch"
            | "catch"
            | "return"
            | "throw"
            | "else"
            | "do"
            | "try"
            | "finally"
            | "match"
            | "loop"
    )
}

const DEFINITION_PREFIXES: &[(&str, SymbolKind)] = &[
    ("export async function ", SymbolKind::Function),
    ("export default async function ", SymbolKind::Function),
    ("export default function ", SymbolKind::Function),
    ("export function ", SymbolKind::Function),
    ("async function ", SymbolKind::Function),
    ("function ", SymbolKind::Function),
    ("export abstract class ", SymbolKind::Class),
    ("export default class ", SymbolKind::Class),
    ("export class ", SymbolKind::Class),
    ("abstract class ", SymbolKind::Class),
    ("class ", SymbolKind::Class),
    ("export interface ", SymbolKind::Interface),
    ("interface ", SymbolKind::Interface),
    ("export type ", SymbolKind::Type),
    ("type ", SymbolKind::Type),
    ("export const ", SymbolKind::Const),
    ("export let ", SymbolKind::Const),
    ("const ", SymbolKind::Const),
    ("pub async fn ", SymbolKind::Function),
    ("pub fn ", SymbolKind::Function),
    ("async fn ", SymbolKind::Function),
    ("fn ", SymbolKind::Function),
    ("pub struct ", SymbolKind::Class),
    ("struct ", SymbolKind::Class),
    ("pub enum ", SymbolKind::Type),
    ("enum ", SymbolKind::Type),
    ("pub trait ", SymbolKind::Interface),
    ("trait ", SymbolKind::Interface),
    ("impl ", SymbolKind::Class),
    ("impl<", SymbolKind::Class),
    ("async def ", SymbolKind::Function),
    ("def ", SymbolKind::Function),
    ("func ", SymbolKind::Function),
    ("public class ", SymbolKind::Class),
    ("private class ", SymbolKind::Class),
    ("protected class ", SymbolKind::Class),
    ("public interface ", SymbolKind::Interface),
    ("public enum ", SymbolKind::Type),
    ("public function ", SymbolKind::Function),
    ("private function ", SymbolKind::Function),
    ("protected function ", SymbolKind::Function),
    ("namespace ", SymbolKind::Class),
    ("module ", SymbolKind::Class),
];

#[inline]
fn is_word_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}

#[inline]
fn is_word_char(b: u8) -> bool {
    is_word_start(b) || b.is_ascii_digit()
}

#[inline]
fn trim_js_start(s: &str) -> &str {
    s.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{FEFF}')
}

fn read_identifier_at(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let mut cursor = 0usize;
    while cursor < bytes.len()
        && (bytes[cursor] == b' ' || bytes[cursor] == b'\t' || bytes[cursor] == b'*')
    {
        cursor += 1;
    }
    if cursor >= bytes.len() || !is_word_start(bytes[cursor]) {
        return None;
    }
    let begin = cursor;
    while cursor < bytes.len() && is_word_char(bytes[cursor]) {
        cursor += 1;
    }
    let name = &text[begin..cursor];
    if is_control_word(name) {
        None
    } else {
        Some(name)
    }
}

fn go_receiver_cleared(rest: &str) -> &str {
    let trimmed = trim_js_start(rest);
    if !trimmed.starts_with('(') {
        return trimmed;
    }
    match trimmed.find(')') {
        Some(close) => trim_js_start(&trimmed[close + 1..]),
        None => trimmed,
    }
}

fn match_method_header(trimmed: &str, indent: usize) -> Option<SymbolKind> {
    if !(1..=6).contains(&indent) {
        return None;
    }
    if !trimmed.ends_with('{') && !trimmed.contains("):") {
        return None;
    }
    let mut rest = trimmed;
    for modifier in [
        "public ",
        "private ",
        "protected ",
        "static ",
        "readonly ",
        "override ",
        "async ",
        "get ",
        "set ",
    ] {
        if let Some(after) = rest.strip_prefix(modifier) {
            rest = trim_js_start(after);
        }
    }
    let name = read_identifier_at(rest)?;
    let after = trim_js_start(&rest[name.len()..]);
    if !after.starts_with('(') && !after.starts_with('<') {
        return None;
    }
    Some(SymbolKind::Method)
}

fn match_arrow_const_header(trimmed: &str, indent: usize) -> Option<SymbolKind> {
    let mut rest = trimmed;
    if let Some(after) = rest.strip_prefix("export default ") {
        rest = trim_js_start(after);
    } else if let Some(after) = rest.strip_prefix("export ") {
        rest = trim_js_start(after);
    }
    for kw in ["const ", "let ", "var "] {
        if let Some(after) = rest.strip_prefix(kw) {
            let rest2 = trim_js_start(after);
            let _name = read_identifier_at(rest2)?;
            let eq = rest2.find('=')?;
            let rhs = trim_js_start(&rest2[eq + 1..]);
            if rhs.contains("=>") || rhs.starts_with("async ") || rhs.starts_with("function") {
                return Some(SymbolKind::Function);
            }
            if indent == 0 {
                return Some(SymbolKind::Const);
            }
            return None;
        }
    }
    None
}

fn detect_line_symbol(line: &str) -> Option<SymbolKind> {
    let bytes = line.as_bytes();
    let mut indent = 0usize;
    while indent < bytes.len() && (bytes[indent] == b' ' || bytes[indent] == b'\t') {
        indent += 1;
    }
    let trimmed = &line[indent..];
    if trimmed.is_empty()
        || trimmed.starts_with("//")
        || trimmed.starts_with('#')
        || trimmed.starts_with('*')
        || trimmed.starts_with("/*")
    {
        return None;
    }
    if let Some(kind) = match_arrow_const_header(trimmed, indent) {
        return Some(kind);
    }
    for &(prefix, kind) in DEFINITION_PREFIXES {
        if let Some(after) = trimmed.strip_prefix(prefix) {
            let rest = if prefix == "func " {
                go_receiver_cleared(after)
            } else {
                after
            };
            if read_identifier_at(rest).is_none() {
                return None;
            }
            if kind == SymbolKind::Const && indent > 0 {
                return None;
            }
            return Some(kind);
        }
    }
    match_method_header(trimmed, indent)
}

fn split_identifier_into(token: &str, out: &mut Vec<String>) {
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

fn file_stem_tokens(file_path: &str) -> FxHashSet<String> {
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

#[inline]
fn tokenize_line_ascii(
    line: &str,
    term_map: &FxHashMap<&str, usize>,
    line_tf: &mut [u32],
    lower_buf: &mut Vec<u8>,
) -> usize {
    let bytes = line.as_bytes();
    let n = bytes.len();
    let mut total_tokens = 0usize;
    let mut i = 0usize;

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
        let tok_len = i - start;
        if tok_len < 2 {
            continue;
        }
        let tok = &bytes[start..i];
        lower_buf.clear();
        lower_buf.extend(tok.iter().map(|c| c.to_ascii_lowercase()));

        total_tokens += 1;
        if let Ok(s) = std::str::from_utf8(lower_buf) {
            if let Some(&idx) = term_map.get(s) {
                line_tf[idx] += 1;
            }
        }

        if has_sep {
            let mut part_count = 0usize;
            let mut p_start = 0usize;
            for j in 0..tok_len {
                if lower_buf[j] == b'_' || lower_buf[j] == b'-' {
                    if j - p_start >= 2 {
                        part_count += 1;
                    }
                    p_start = j + 1;
                }
            }
            if tok_len - p_start >= 2 {
                part_count += 1;
            }
            if part_count >= 2 {
                total_tokens += part_count;
                let mut p_start = 0usize;
                for j in 0..tok_len {
                    if lower_buf[j] == b'_' || lower_buf[j] == b'-' {
                        if j - p_start >= 2 {
                            if let Ok(s) = std::str::from_utf8(&lower_buf[p_start..j]) {
                                if let Some(&idx) = term_map.get(s) {
                                    line_tf[idx] += 1;
                                }
                            }
                        }
                        p_start = j + 1;
                    }
                }
                if tok_len - p_start >= 2 {
                    if let Ok(s) = std::str::from_utf8(&lower_buf[p_start..tok_len]) {
                        if let Some(&idx) = term_map.get(s) {
                            line_tf[idx] += 1;
                        }
                    }
                }
            }
        } else {
            let mut part_count = 0usize;
            let mut p_start = 0usize;
            for j in 1..tok_len {
                if tok[j].is_ascii_uppercase() {
                    let prev = tok[j - 1];
                    let prev_ok = prev.is_ascii_lowercase() || prev.is_ascii_digit();
                    let next_ok = j + 1 < tok_len && tok[j + 1].is_ascii_lowercase();
                    if prev_ok || next_ok {
                        if j - p_start >= 2 {
                            part_count += 1;
                        }
                        p_start = j;
                    }
                }
            }
            if tok_len - p_start >= 2 {
                part_count += 1;
            }
            if part_count >= 2 {
                total_tokens += part_count;
                let mut p_start = 0usize;
                for j in 1..tok_len {
                    if tok[j].is_ascii_uppercase() {
                        let prev = tok[j - 1];
                        let prev_ok = prev.is_ascii_lowercase() || prev.is_ascii_digit();
                        let next_ok = j + 1 < tok_len && tok[j + 1].is_ascii_lowercase();
                        if prev_ok || next_ok {
                            if j - p_start >= 2 {
                                if let Ok(s) = std::str::from_utf8(&lower_buf[p_start..j]) {
                                    if let Some(&idx) = term_map.get(s) {
                                        line_tf[idx] += 1;
                                    }
                                }
                            }
                            p_start = j;
                        }
                    }
                }
                if tok_len - p_start >= 2 {
                    if let Ok(s) = std::str::from_utf8(&lower_buf[p_start..tok_len]) {
                        if let Some(&idx) = term_map.get(s) {
                            line_tf[idx] += 1;
                        }
                    }
                }
            }
        }
    }

    total_tokens
}

fn tokenize_line_unicode(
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

#[napi(js_name = "findBm25LinesInFile")]
pub fn find_bm25_lines_in_file(
    lines: Vec<String>,
    query_terms: Vec<String>,
    file_path: Option<String>,
) -> Result<Vec<Bm25Match>> {
    let mut filtered: Vec<String> = Vec::with_capacity(query_terms.len());
    let mut seen: FxHashSet<String> = FxHashSet::default();
    for term in query_terms {
        let normalized = term.to_lowercase();
        if normalized.encode_utf16().count() >= 2
            && !is_stopword(&normalized)
            && seen.insert(normalized.clone())
        {
            filtered.push(normalized);
        }
    }
    let m = filtered.len();
    if m < 2 {
        return Ok(Vec::new());
    }

    let k1: f64 = 1.5;
    let b: f64 = 0.5;
    let avgdl: f64 = 12.0;

    let stem_parts = match file_path.as_deref() {
        Some(fp) if !fp.is_empty() => file_stem_tokens(fp),
        _ => FxHashSet::default(),
    };
    let stem_len = stem_parts.len();

    let mut term_map: FxHashMap<&str, usize> =
        FxHashMap::with_capacity_and_hasher(m, Default::default());
    let mut stem_tf: Vec<u32> = vec![0; m];
    for (idx, term) in filtered.iter().enumerate() {
        term_map.insert(term.as_str(), idx);
        if stem_parts.contains(term.as_str()) {
            stem_tf[idx] = 1;
        }
    }

    let n = lines.len();
    let mut line_tok_counts: Vec<usize> = vec![0; n];
    let mut tf_grid: Vec<u32> = vec![0; n * m];
    let mut df: Vec<u32> = vec![0; m];
    let mut lower_buf: Vec<u8> = Vec::with_capacity(128);
    let mut parts_buf: Vec<String> = Vec::with_capacity(16);

    for (i, line) in lines.iter().enumerate() {
        let row = &mut tf_grid[i * m..(i + 1) * m];
        let count = if line.is_ascii() {
            tokenize_line_ascii(line, &term_map, row, &mut lower_buf)
        } else {
            tokenize_line_unicode(line, &term_map, row, &mut parts_buf)
        };
        line_tok_counts[i] = count;
        if count > 0 {
            for t_idx in 0..m {
                if row[t_idx] > 0 {
                    df[t_idx] += 1;
                }
            }
        }
    }

    let n_docs = n.max(1) as f64;
    let mut idf: Vec<f64> = Vec::with_capacity(m);
    for &doc_freq in &df {
        let dff = doc_freq as f64;
        let val = (1.0 + (n_docs - dff + 0.5) / (dff + 0.5)).ln();
        idf.push(val.max(0.2));
    }

    let min_required = ((m as f64 * 0.5).ceil() as usize).max(2);
    let mut scored: Vec<(usize, f64)> = Vec::new();

    for index in 0..n {
        let cur_count = line_tok_counts[index];
        if cur_count == 0 {
            continue;
        }
        let prev_count = if index > 0 { line_tok_counts[index - 1] } else { 0 };
        let next_count = if index + 1 < n { line_tok_counts[index + 1] } else { 0 };
        let doc_len = (prev_count + cur_count + next_count + stem_len).max(1) as f64;

        let cur_row = &tf_grid[index * m..(index + 1) * m];
        let prev_row = if index > 0 {
            Some(&tf_grid[(index - 1) * m..index * m])
        } else {
            None
        };
        let next_row = if index + 1 < n {
            Some(&tf_grid[(index + 1) * m..(index + 2) * m])
        } else {
            None
        };

        let mut matched_in_window = 0usize;
        let mut matched_on_line = 0usize;
        let mut bm25 = 0.0f64;

        for t_idx in 0..m {
            let cur_tf = cur_row[t_idx];
            let freq = cur_tf
                + prev_row.map_or(0, |r| r[t_idx])
                + next_row.map_or(0, |r| r[t_idx])
                + stem_tf[t_idx];
            if freq > 0 {
                matched_in_window += 1;
                let ff = freq as f64;
                let tf_part = (ff * (k1 + 1.0)) / (ff + k1 * (1.0 - b + b * (doc_len / avgdl)));
                bm25 += idf[t_idx] * tf_part;
            }
            if cur_tf > 0 {
                matched_on_line += 1;
            }
        }

        if matched_in_window < min_required || matched_on_line == 0 {
            continue;
        }

        let coverage = matched_in_window as f64 / m as f64;
        let coverage_boost = 1.0 + coverage.powf(1.5) * 2.0;
        let node_boost = match detect_line_symbol(&lines[index]) {
            Some(kind) => node_kind_boost(kind) * 1.5,
            None => 1.0,
        };
        scored.push((index, bm25 * coverage_boost * node_boost));
    }

    scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut picked: Vec<(usize, f64)> = Vec::with_capacity(5);
    for item in scored {
        if picked.iter().any(|existing| existing.0.abs_diff(item.0) <= 2) {
            continue;
        }
        picked.push(item);
        if picked.len() >= 5 {
            break;
        }
    }
    picked.sort_by_key(|item| item.0);

    Ok(picked
        .into_iter()
        .map(|(index, score)| Bm25Match {
            index: index as u32,
            score,
        })
        .collect())
}
