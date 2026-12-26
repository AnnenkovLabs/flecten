//! Growing blocks to the definitions around them.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use fl_ports::{ReadTracker, ShownRange};
use fl_text::{split_identifier, tokenize_identifier_terms};
use fl_tool_util::{CodeSymbol, enclosing_symbol_for_line, extract_code_symbols_for_file};

use super::block::{Block, Line, shown};

const MAX_DEFINITION_LINES: usize = 25;
const EXPANDED_BLOCKS: usize = 5;
const EXPANDED_DEFINITIONS: usize = 3;

/// A file read once for the blocks of it.
pub(super) struct Source {
    pub full: PathBuf,
    pub lines: Vec<String>,
}

fn line_of(source: &[impl AsRef<str>], number: usize, matched: bool) -> Line {
    let text = source.get(number - 1).map_or("", AsRef::as_ref);
    Line {
        number,
        matched,
        text: shown(text),
    }
}

/// How far above a match the signature of its definition may be to still come along.
fn reach(context: usize) -> usize {
    (context + 6).max(12)
}

/// Blocks around matches at these line indexes, one per stretch of neighbouring lines.
pub(super) fn blocks_around(
    lines: &[&str],
    matches: &[usize],
    context: usize,
    path: &str,
) -> Vec<Block> {
    let symbols = if context > 0 {
        extract_code_symbols_for_file(path, lines)
    } else {
        Vec::new()
    };
    let matching: HashSet<usize> = matches.iter().copied().collect();
    let mut blocks: Vec<Block> = Vec::new();
    // The index after the last line of the last block.
    let mut end = 0;
    for &index in matches {
        let mut from = index.saturating_sub(context);
        let to = (index + context).min(lines.len().saturating_sub(1));
        if context > 0
            && let Some(symbol) = enclosing_symbol_for_line(&symbols, index + 1)
            && index + 1 - symbol.start_line <= reach(context)
        {
            from = from.min(symbol.start_line.saturating_sub(1));
        }
        if blocks.is_empty() || from > end {
            blocks.push(Block {
                path: path.to_owned(),
                matches: 0,
                lines: Vec::new(),
            });
            end = from;
        }
        let Some(block) = blocks.last_mut() else {
            continue;
        };
        for at in from.max(end)..=to {
            let matched = matching.contains(&at);
            block.matches += usize::from(matched);
            block.lines.push(line_of(lines, at + 1, matched));
        }
        end = end.max(to + 1);
    }
    blocks
}

/// The top blocks, with the signature above them when context is asked, and otherwise with the whole
/// body of a short definition that the query names, unless the model has seen it.
pub(super) fn expand_top(
    mut blocks: Vec<Block>,
    context: usize,
    pattern: &str,
    sources: &HashMap<String, Source>,
    reads: &dyn ReadTracker,
) -> Vec<Block> {
    let query: HashSet<String> = tokenize_identifier_terms(pattern).into_iter().collect();
    let mut symbols: HashMap<&str, Vec<CodeSymbol>> = HashMap::new();
    let mut expanded = 0;
    for block in blocks.iter_mut().take(EXPANDED_BLOCKS) {
        let Some((path, source)) = sources.get_key_value(&block.path) else {
            continue;
        };
        let symbols = symbols.entry(path).or_insert_with(|| {
            let lines: Vec<&str> = source.lines.iter().map(String::as_str).collect();
            extract_code_symbols_for_file(path, &lines)
        });
        let Some(first) = block
            .lines
            .iter()
            .find(|line| line.matched)
            .or(block.lines.first())
            .map(|line| line.number)
        else {
            continue;
        };
        let Some(symbol) = enclosing_symbol_for_line(symbols, first) else {
            continue;
        };
        let (start, end) = (symbol.start_line, symbol.end_line);
        if context > 0 {
            if start < block.first_line() && first.saturating_sub(start) <= reach(context) {
                let above: Vec<Line> = (start..block.first_line())
                    .map(|number| line_of(&source.lines, number, false))
                    .collect();
                block.lines.splice(0..0, above);
            }
            continue;
        }
        let span = (end + 1).saturating_sub(start);
        if expanded >= EXPANDED_DEFINITIONS
            || first != start
            || span <= 1
            || span > MAX_DEFINITION_LINES
        {
            continue;
        }
        if !query.contains(&symbol.name.to_lowercase())
            && !split_identifier(&symbol.name)
                .iter()
                .any(|part| query.contains(part))
        {
            continue;
        }
        let body = source.lines[(start - 1).min(source.lines.len())..end.min(source.lines.len())]
            .join("\n");
        let full = source.full.to_string_lossy();
        let range = ShownRange {
            path: &full,
            start,
            end,
        };
        if reads.mark_symbol_shown(range, &body) {
            continue;
        }
        let last = block.lines.last().map_or(first, |line| line.number);
        if end <= last {
            continue;
        }
        block
            .lines
            .extend((last + 1..=end).map(|number| line_of(&source.lines, number, false)));
        expanded += 1;
    }
    blocks
}
