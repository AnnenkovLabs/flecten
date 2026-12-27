//! What a search shows when the pattern matches nowhere but its words are close by.

use fl_base::Result;
use fl_base::strings::locale_compare;
use fl_events::ToolResult;
use fl_ports::ToolContext;
use fl_text::{find_bm25_lines_in_file, is_stopword, tokenize_identifier_terms};
use fl_tool_util::{SearchContext, can_read_search_path, decode_file_bytes};
use serde_json::json;

use super::expand::blocks_around;
use super::file::FileOptions;
use super::output::show;
use super::pattern::{Pattern, PatternOptions};
use super::rank::file_path_penalty;
use super::run::{DEFAULT_LIMIT, Scope, shown_path};
use crate::support::{split_lines, succeeded};

const MAX_TERMS: usize = 12;
const MAX_CANDIDATES: usize = 250;
const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// Words of the query worth looking for, without the common ones where enough others are left.
fn search_terms(terms: &[String]) -> Vec<&str> {
    let mut all: Vec<&str> = Vec::new();
    for term in terms {
        if term.len() >= 2 && !all.contains(&term.as_str()) {
            all.push(term);
        }
    }
    let rare: Vec<&str> = all
        .iter()
        .copied()
        .filter(|term| !is_stopword(term))
        .collect();
    let mut chosen = if rare.len() >= 2 { rare } else { all };
    chosen.truncate(MAX_TERMS);
    chosen
}

/// Files that hold any of the words, the likeliest first.
async fn candidates(scope: &Scope, words: &str, context: &ToolContext) -> Result<Vec<String>> {
    let pattern = Pattern::new(
        words,
        &PatternOptions {
            literal: false,
            case_insensitive: true,
            multiline: false,
        },
    )?;
    let options = FileOptions {
        before: 0,
        after: 0,
        max_count: Some(1),
        multiline: false,
        walked: true,
    };
    let (hits, ..) = scope.search(pattern, options, context).await?;
    let mut found: Vec<(f64, String)> = hits
        .into_iter()
        .map(|hit| {
            let penalty = file_path_penalty(&shown_path(scope, &hit.relative, context));
            (penalty, hit.relative)
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| locale_compare(&a.1, &b.1)));
    found.truncate(MAX_CANDIDATES);
    Ok(found.into_iter().map(|(_, path)| path).collect())
}

pub(super) async fn search(scope: &Scope, context: &ToolContext) -> Result<Option<ToolResult>> {
    let args = &scope.args;
    let query = tokenize_identifier_terms(&args.pattern);
    let terms = search_terms(&query);
    if terms.len() < 2 {
        return Ok(None);
    }
    let files = if scope.is_file {
        scope
            .root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .into_iter()
            .collect()
    } else {
        candidates(scope, &terms.join("|"), context).await?
    };
    let limit = args.max_results.unwrap_or(DEFAULT_LIMIT);
    let context_lines = args.context.unwrap_or_else(|| {
        args.before_context
            .unwrap_or(0)
            .max(args.after_context.unwrap_or(0))
    });
    let permissions = SearchContext::from(context);
    let mut blocks = Vec::new();
    for relative in files {
        context.signal.check()?;
        let full = scope.folder().join(&relative);
        if !std::fs::metadata(&full)
            .is_ok_and(|info| info.is_file() && info.len() <= MAX_FILE_BYTES)
            || !can_read_search_path(&permissions, &full, "grep").await
        {
            continue;
        }
        let Ok(bytes) = tokio::fs::read(&full).await else {
            continue;
        };
        let decoded = decode_file_bytes(&bytes).text;
        let text = decoded.strip_prefix('\u{feff}').unwrap_or(&decoded);
        if text.contains('\0') {
            continue;
        }
        let path = shown_path(scope, &relative, context);
        let lines = split_lines(text);
        let mut hits: Vec<usize> = find_bm25_lines_in_file(&lines, &query, Some(&path))
            .into_iter()
            .map(|hit| hit.index)
            .collect();
        if hits.is_empty() {
            continue;
        }
        hits.truncate(limit);
        context.reads.record(&full.to_string_lossy(), &decoded);
        blocks.extend(blocks_around(&lines, &hits, context_lines, &path));
    }
    if blocks.is_empty() {
        return Ok(None);
    }
    let rendered = show(
        blocks,
        &args.pattern,
        context_lines,
        context_lines > 0,
        limit,
        args.offset.unwrap_or(0),
        context,
    );
    let mut output = rendered.lines;
    output.push("[No exact regex matches; showing BM25 identifier matches]".into());
    if rendered.truncated {
        output.push(format!(
            "[{limit} matches limit reached; refine the pattern]"
        ));
    }
    Ok(Some(succeeded(
        output.join("\n"),
        json!({ "kind": "search", "pattern": args.pattern, "count": rendered.count }),
    )))
}
