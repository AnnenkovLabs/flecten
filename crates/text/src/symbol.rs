//! Which definition a source line starts, and how much a ranking should favour it.

use crate::js;

/// What kind of definition a line starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolKind {
    Function,
    Method,
    Class,
    Interface,
    Type,
    Const,
}

/// A definition found at the start of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineSymbol<'a> {
    pub name: &'a str,
    pub kind: SymbolKind,
    /// Count of leading spaces and tabs.
    pub indent: usize,
}

/// Ranking weight of a definition kind.
pub fn node_kind_boost(kind: SymbolKind) -> f64 {
    match kind {
        SymbolKind::Function | SymbolKind::Method => 2.0,
        SymbolKind::Class | SymbolKind::Interface => 1.8,
        SymbolKind::Type => 1.6,
        SymbolKind::Const => 1.3,
    }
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
    ("export enum ", SymbolKind::Type),
    ("type ", SymbolKind::Type),
    ("export const ", SymbolKind::Const),
    ("export let ", SymbolKind::Const),
    ("pub const fn ", SymbolKind::Function),
    ("const fn ", SymbolKind::Function),
    ("const ", SymbolKind::Const),
    ("pub const ", SymbolKind::Const),
    ("pub type ", SymbolKind::Type),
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
    let trimmed = js::trim_start(rest);
    if !trimmed.starts_with('(') {
        return trimmed;
    }
    match trimmed.find(')') {
        Some(close) => js::trim_start(&trimmed[close + 1..]),
        None => trimmed,
    }
}

fn match_method_header(trimmed: &str, indent: usize) -> Option<(SymbolKind, &str)> {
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
            rest = js::trim_start(after);
        }
    }
    let name = read_identifier_at(rest)?;
    let after = js::trim_start(&rest[name.len()..]);
    if !after.starts_with('(') && !after.starts_with('<') {
        return None;
    }
    Some((SymbolKind::Method, name))
}

fn match_arrow_const_header(trimmed: &str, indent: usize) -> Option<(SymbolKind, &str)> {
    let mut rest = trimmed;
    if let Some(after) = rest.strip_prefix("export default ") {
        rest = js::trim_start(after);
    } else if let Some(after) = rest.strip_prefix("export ") {
        rest = js::trim_start(after);
    }
    for kw in ["const ", "let ", "var "] {
        if let Some(after) = rest.strip_prefix(kw) {
            let rest2 = js::trim_start(after);
            let name = read_identifier_at(rest2)?;
            let eq = rest2.find('=')?;
            let rhs = js::trim_start(&rest2[eq + 1..]);
            if rhs.contains("=>") || rhs.starts_with("async ") || rhs.starts_with("function") {
                return Some((SymbolKind::Function, name));
            }
            if indent == 0 {
                return Some((SymbolKind::Const, name));
            }
            return None;
        }
    }
    None
}

/// The definition a source line starts, judged by its leading keywords.
pub fn detect_line_symbol(line: &str) -> Option<LineSymbol<'_>> {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let trimmed = &line[indent..];
    if trimmed.is_empty()
        || ["//", "#", "*", "/*"]
            .iter()
            .any(|p| trimmed.starts_with(p))
    {
        return None;
    }
    // `pub(crate)` and its like say who sees a definition, not what it is.
    let trimmed = trimmed
        .strip_prefix("pub(")
        .and_then(|rest| rest.split_once(") "))
        .map_or(trimmed, |(_, definition)| definition);
    let symbol = |(kind, name)| LineSymbol { name, kind, indent };
    if let Some(found) = match_arrow_const_header(trimmed, indent) {
        return Some(symbol(found));
    }
    for &(prefix, kind) in DEFINITION_PREFIXES {
        if let Some(after) = trimmed.strip_prefix(prefix) {
            let rest = if prefix == "func " {
                go_receiver_cleared(after)
            } else {
                after
            };
            let name = read_identifier_at(rest)?;
            if kind == SymbolKind::Const && indent > 0 {
                return None;
            }
            return Some(symbol((kind, name)));
        }
    }
    match_method_header(trimmed, indent).map(symbol)
}
