//! The matches of a search as the text of the result.

use std::collections::HashMap;
use std::path::Path;

use fl_base::strings::locale_compare;
use fl_events::ToolResult;
use fl_ports::{ReadTracker, ToolContext};
use fl_tool_util::{decode_file_bytes, resolve_tool_path};
use serde_json::json;

use super::block::{Block, Line, shown};
use super::expand::{Source, expand_top};
use super::rank::rank;
use super::render::render;
use super::run::{DEFAULT_LIMIT, Scope, shown_path};
use super::tree::FileHits;
use crate::support::{split_lines, succeeded};

const MAX_SOURCE_BYTES: u64 = 1024 * 1024;
/// How many of the best blocks have their files read, to prime edits of them.
const PRIMED_BLOCKS: usize = 10;

/// Reads the files of the best blocks and remembers them as read.
fn sources(blocks: &[Block], cwd: &Path, reads: &dyn ReadTracker) -> HashMap<String, Source> {
    let mut sources = HashMap::new();
    for block in blocks.iter().take(PRIMED_BLOCKS) {
        if sources.contains_key(&block.path) {
            continue;
        }
        let full = resolve_tool_path(cwd, &block.path);
        if !std::fs::metadata(&full).is_ok_and(|info| info.len() <= MAX_SOURCE_BYTES) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&full) else {
            continue;
        };
        let text = decode_file_bytes(&bytes).text;
        reads.record_glimpsed(&full.to_string_lossy(), &text);
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let lines = split_lines(text).into_iter().map(str::to_owned).collect();
        sources.insert(block.path.clone(), Source { full, lines });
    }
    sources
}

/// Ranked and expanded blocks as lines, and how many matches they hold.
pub(super) fn show(
    blocks: Vec<Block>,
    pattern: &str,
    context_lines: usize,
    has_context: bool,
    limit: usize,
    offset: usize,
    context: &ToolContext,
) -> super::render::Rendered {
    let blocks = rank(blocks, pattern);
    let reads = context.reads.as_ref();
    let sources = sources(&blocks, &context.cwd, reads);
    let blocks = expand_top(blocks, context_lines, pattern, &sources, reads);
    render(&blocks, has_context, limit, offset)
}

fn blocks_of(hit: FileHits, path: &str, has_context: bool, blocks: &mut Vec<Block>) {
    let first = blocks.len();
    // The number of the last line taken.
    let mut last = 0;
    for record in hit.records {
        if blocks.len() == first || !has_context || record.line > last + 1 {
            blocks.push(Block {
                path: path.to_owned(),
                matches: 0,
                lines: Vec::new(),
            });
        }
        let Some(block) = blocks.last_mut() else {
            continue;
        };
        for (at, text) in record.lines.iter().enumerate() {
            last = record.line + at;
            block.matches += usize::from(record.matched);
            block.lines.push(Line {
                number: last,
                matched: record.matched,
                text: shown(text),
            });
        }
    }
}

pub(super) fn result(
    scope: &Scope,
    hits: Vec<FileHits>,
    capped: bool,
    context: &ToolContext,
) -> ToolResult {
    let args = &scope.args;
    let limit = args.max_results.unwrap_or(DEFAULT_LIMIT);
    let offset = args.offset.unwrap_or(0);
    let listing = args.files_with_matches || args.count;
    let (mut output, count, truncated) = if listing {
        let mut files: Vec<(String, usize)> = hits
            .into_iter()
            .map(|hit| {
                let lines = hit
                    .records
                    .iter()
                    .filter(|record| record.matched)
                    .map(|record| record.lines.len())
                    .sum();
                (shown_path(scope, &hit.relative, context), lines)
            })
            .collect();
        files.sort_by(|left, right| locale_compare(&left.0, &right.0));
        let truncated = files.len() > offset.saturating_add(limit);
        let lines: Vec<String> = files
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|(path, count)| {
                if args.files_with_matches {
                    path
                } else {
                    format!("{path}:{count}")
                }
            })
            .collect();
        let count = lines.len();
        (lines, count, truncated)
    } else {
        let surrounding = [args.context, args.before_context, args.after_context];
        let has_context = surrounding.iter().any(|lines| lines.is_some_and(|n| n > 0));
        let context_lines = args.context.unwrap_or_else(|| {
            args.before_context
                .unwrap_or(0)
                .max(args.after_context.unwrap_or(0))
        });
        let mut blocks = Vec::new();
        for hit in hits {
            let path = shown_path(scope, &hit.relative, context);
            blocks_of(hit, &path, has_context, &mut blocks);
        }
        let rendered = show(
            blocks,
            &args.pattern,
            context_lines,
            has_context,
            limit,
            offset,
            context,
        );
        (rendered.lines, rendered.count, rendered.truncated)
    };
    if truncated {
        let unit = if listing { "files" } else { "matches" };
        output.push(format!(
            "[{limit} {unit} limit reached; refine the pattern]"
        ));
    }
    if capped {
        // Which files got in depends on the threads of the search.
        output.push(
            "[Output capped part way through the search: another call can see other files, so offset does not continue this one; narrow the pattern or path]".into(),
        );
    }
    let mut output = output.join("\n");
    if output.is_empty() {
        output = "No matches found".into();
    }
    succeeded(
        output,
        json!({ "kind": "search", "pattern": args.pattern, "count": count }),
    )
}
