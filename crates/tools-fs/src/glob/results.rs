//! Order, paging and the data of a list of paths.

use std::path::Path;
use std::time::SystemTime;

use fl_base::strings::locale_compare;
use fl_events::ToolResult;
use fl_tool_util::resolve_tool_path;
use serde_json::json;

use super::{GlobArgs, Mode, Sort};
use crate::support::succeeded;

pub(super) const MAX_COLLECT: usize = 2 * 1024 * 1024;
/// Above this many paths asking each for its time costs more than it tells.
const MAX_STAT: usize = 1_500;
const DEFAULT_LIMIT: usize = 500;

fn sort(args: &GlobArgs, cwd: &Path, mut results: Vec<String>) -> Vec<String> {
    results.sort_by(|left, right| locale_compare(left, right));
    let by_path = args.mode == Some(Mode::Entries) || args.sort == Some(Sort::Path);
    if by_path || results.len() <= 1 || results.len() > MAX_STAT {
        return results;
    }
    results.sort_by_cached_key(|path| {
        let modified = std::fs::metadata(resolve_tool_path(cwd, path))
            .and_then(|info| info.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        std::cmp::Reverse(modified)
    });
    results
}

pub(super) fn finish(
    args: &GlobArgs,
    cwd: &Path,
    results: Vec<String>,
    capped: bool,
) -> ToolResult {
    let results = sort(args, cwd, results);
    let limit = args.max_results.unwrap_or(DEFAULT_LIMIT);
    let offset = args.offset.unwrap_or(0);
    let entries = args.mode == Some(Mode::Entries);
    let mode = if entries { "entries" } else { "files" };
    if results.is_empty() {
        let text = if capped {
            format!(
                "No match in the files looked at: the list was capped at {MAX_COLLECT} bytes before the end. Search a narrower path."
            )
        } else {
            "No files found matching pattern".to_owned()
        };
        return succeeded(
            text,
            json!({
                "kind": "glob", "pattern": args.pattern, "mode": mode, "count": 0,
                "offset": offset, "total": if capped { None } else { Some(0) },
                "totalAtLeast": 0, "nextOffset": null, "complete": !capped,
            }),
        );
    }
    let total = results.len();
    let shown = &results[offset.min(total)..offset.saturating_add(limit).min(total)];
    let next = offset + shown.len();
    let mut output = shown.join("\n");
    if total > offset.saturating_add(limit) {
        let noun = if entries { "entries" } else { "files" };
        let least = if capped { "at least " } else { "" };
        output.push_str(&format!(
            "\n\n[Showing {} of {least}{total} {noun}. Use offset={next} to continue, or narrow path/pattern.]",
            shown.len()
        ));
    } else if capped {
        output.push_str(&format!(
            "\n\n[File list capped at {MAX_COLLECT} bytes; refine the pattern.]"
        ));
    }
    succeeded(
        output,
        json!({
            "kind": "glob", "pattern": args.pattern, "mode": mode, "count": shown.len(),
            "offset": offset, "total": if capped { None } else { Some(total) },
            "totalAtLeast": total,
            "nextOffset": if total > next { Some(next) } else { None },
            "complete": !capped,
        }),
    )
}
