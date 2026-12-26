//! Definitions of a source file with their line ranges, for any language.

use fl_text::{SymbolKind, detect_line_symbol};

use crate::ast_symbols::{extract_js_ts_symbols, is_js_ts_file};

/// A definition and the lines `start_line..=end_line` it covers, counted from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeSymbol {
    pub name: String,
    pub kind: SymbolKind,
    pub start_line: usize,
    pub end_line: usize,
    /// Set only for JavaScript and TypeScript.
    pub exported: bool,
    /// The header of the definition, only for JavaScript and TypeScript.
    pub signature: Option<String>,
}

/// Whether the `'` that `rest` starts with begins a lifetime rather than a quoted text.
fn is_lifetime(before: &str, rest: &str) -> bool {
    let name = rest[1..]
        .find(|char: char| !(char.is_alphanumeric() || char == '_'))
        .unwrap_or(rest.len() - 1);
    let after = rest[1 + name..].chars().next();
    if name == 0 || after == Some('\'') {
        return false;
    }
    before.ends_with(['&', '<'])
        || (before.ends_with(", ") && matches!(after, Some('>' | ',' | ':')))
        || ((before.ends_with(": ") || before.ends_with("+ "))
            && matches!(after, Some('>' | ',' | ')' | ' ')))
}

fn brace_delta(line: &str, in_block_comment: &mut bool) -> i64 {
    let mut delta = 0;
    let mut quote = None;
    let mut chars = line.char_indices().peekable();
    while let Some((at, char)) = chars.next() {
        let next = chars.peek().map(|&(_, next)| next);
        if *in_block_comment {
            if char == '*' && next == Some('/') {
                chars.next();
                *in_block_comment = false;
            }
            continue;
        }
        match (quote, char) {
            (_, '\\') => {
                chars.next();
            }
            (Some(open), _) if open == char => quote = None,
            (Some(_), _) => {}
            (None, '\'') if is_lifetime(&line[..at], &line[at..]) => {}
            (None, '\'' | '"' | '`') => quote = Some(char),
            (None, '/') if next == Some('/') => break,
            (None, '/') if next == Some('*') => {
                chars.next();
                *in_block_comment = true;
            }
            (None, '{') => delta += 1,
            (None, '}') => delta -= 1,
            (None, _) => {}
        }
    }
    delta
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

fn python_end(lines: &[&str], start: usize, indent: usize) -> usize {
    let mut end = start;
    for (probe, line) in lines.iter().enumerate().skip(start + 1) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if indent_of(line) <= indent {
            break;
        }
        end = probe;
    }
    end
}

fn brace_end(lines: &[&str], start: usize) -> usize {
    let mut in_comment = false;
    let mut balance = brace_delta(lines[start], &mut in_comment);
    let mut opened = lines[start].contains('{');
    let mut end = start;
    for (probe, line) in lines.iter().enumerate().take(start + 401).skip(start + 1) {
        if !opened {
            if !line.contains('{') {
                if line.trim_end().ends_with(';') || probe > start + 6 {
                    break;
                }
                end = probe;
                continue;
            }
            opened = true;
        }
        balance += brace_delta(line, &mut in_comment);
        end = probe;
        if balance <= 0 {
            break;
        }
    }
    end
}

/// Extracts top-level and method symbols by their leading keywords.
pub fn extract_code_symbols(lines: &[&str]) -> Vec<CodeSymbol> {
    let mut symbols = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Some(found) = detect_line_symbol(line) else {
            continue;
        };
        // Decorators and attributes above belong to the definition.
        let decorators = lines[index.saturating_sub(5)..index]
            .iter()
            .rev()
            .take_while(|line| {
                let line = line.trim_start();
                line.starts_with('@') || line.starts_with("#[")
            })
            .count();
        let head = line.trim_start();
        let end = if head.starts_with("def ") || head.starts_with("async def ") {
            python_end(lines, index, found.indent)
        } else {
            brace_end(lines, index)
        };
        symbols.push(CodeSymbol {
            name: found.name.to_owned(),
            kind: found.kind,
            start_line: index + 1 - decorators,
            end_line: end + 1,
            exported: false,
            signature: None,
        });
    }
    symbols
}

/// Symbols by the syntax tree for JavaScript and TypeScript, by keywords for the rest.
pub fn extract_code_symbols_for_file(file_path: &str, lines: &[&str]) -> Vec<CodeSymbol> {
    if is_js_ts_file(file_path) {
        extract_js_ts_symbols(&lines.join("\n"), file_path)
    } else {
        extract_code_symbols(lines)
    }
}

/// The smallest symbol that covers the line; of equal ones the later.
pub fn enclosing_symbol_for_line(symbols: &[CodeSymbol], line: usize) -> Option<&CodeSymbol> {
    symbols
        .iter()
        .rev()
        .filter(|symbol| (symbol.start_line..=symbol.end_line).contains(&line))
        .min_by_key(|symbol| symbol.end_line - symbol.start_line)
}
