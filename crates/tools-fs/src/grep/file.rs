//! The matching and context lines of one file.

use std::io;
use std::path::Path;

use fl_base::{Error, Result};
use fl_tool_util::decode_file_bytes;
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink, SinkContext, SinkMatch};

use super::pattern::Pattern;
use crate::support::split_lines;

/// Larger files are left out of a backtracking search, which holds them in memory.
const MAX_BACKTRACKING_BYTES: u64 = 1024 * 1024;

/// Whether `pattern` leaves the file out for its size, which the answer has to say.
pub(super) fn left_out(pattern: &Pattern, path: &Path) -> bool {
    matches!(pattern, Pattern::Backtracking(_))
        && std::fs::metadata(path).is_ok_and(|info| info.len() > MAX_BACKTRACKING_BYTES)
}

/// One match or context line, or the lines of one match across line breaks.
pub(super) struct Record {
    pub line: usize,
    pub matched: bool,
    pub lines: Vec<String>,
}

#[derive(Clone, Copy)]
pub(super) struct FileOptions {
    pub before: usize,
    pub after: usize,
    /// Matches after which the rest of the file is left.
    pub max_count: Option<usize>,
    pub multiline: bool,
    /// A file found by the walk is left at its first NUL; a named one is searched through.
    pub walked: bool,
}

struct Collect<'a> {
    records: &'a mut Vec<Record>,
    left: usize,
}

fn record(line: u64, matched: bool, bytes: &[u8]) -> Record {
    let text = String::from_utf8_lossy(bytes);
    let lines = split_lines(text.strip_suffix('\n').unwrap_or(&text))
        .into_iter()
        .map(str::to_owned)
        .collect();
    Record {
        line: line as usize,
        matched,
        lines,
    }
}

impl Sink for Collect<'_> {
    type Error = io::Error;

    fn matched(&mut self, _: &Searcher, found: &SinkMatch<'_>) -> io::Result<bool> {
        let Some(left) = self.left.checked_sub(1) else {
            return Ok(false);
        };
        self.left = left;
        let line = found.line_number().unwrap_or(1);
        self.records.push(record(line, true, found.bytes()));
        Ok(true)
    }

    fn context(&mut self, _: &Searcher, found: &SinkContext<'_>) -> io::Result<bool> {
        let line = found.line_number().unwrap_or(1);
        self.records.push(record(line, false, found.bytes()));
        Ok(true)
    }
}

pub(super) fn search_file(
    pattern: &Pattern,
    path: &Path,
    options: FileOptions,
) -> Result<Vec<Record>> {
    match pattern {
        Pattern::Fast(matcher) => {
            let mut records = Vec::new();
            let binary = if options.walked {
                BinaryDetection::quit(0)
            } else {
                BinaryDetection::convert(0)
            };
            SearcherBuilder::new()
                .line_number(true)
                .before_context(options.before)
                .after_context(options.after)
                .multi_line(options.multiline)
                .binary_detection(binary)
                .build()
                .search_path(
                    matcher,
                    path,
                    Collect {
                        records: &mut records,
                        left: options.max_count.unwrap_or(usize::MAX),
                    },
                )
                .map_err(|error| Error::file("search", path, error))?;
            Ok(records)
        }
        Pattern::Backtracking(regex) => backtracking(regex, path, options),
    }
}

fn backtracking(
    regex: &fancy_regex::Regex,
    path: &Path,
    options: FileOptions,
) -> Result<Vec<Record>> {
    let info = std::fs::metadata(path).map_err(|error| Error::file("read", path, error))?;
    if !info.is_file() || info.len() > MAX_BACKTRACKING_BYTES {
        return Ok(Vec::new());
    }
    let bytes = std::fs::read(path).map_err(|error| Error::file("read", path, error))?;
    let text = decode_file_bytes(&bytes).text;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if text.contains('\0') {
        return Ok(Vec::new());
    }
    let lines = split_lines(text.strip_suffix('\n').unwrap_or(text));
    let refused = |error: fancy_regex::Error| Error::invalid(error.to_string());
    let mut matched = vec![false; lines.len()];
    if options.multiline {
        let joined = lines.join("\n");
        let starts: Vec<usize> = lines
            .iter()
            .scan(0, |at, line| {
                let start = *at;
                *at += line.len() + 1;
                Some(start)
            })
            .collect();
        let line_of = |at: usize| {
            starts
                .partition_point(|&start| start <= at)
                .saturating_sub(1)
        };
        for found in regex.find_iter(&joined) {
            let found = found.map_err(refused)?;
            let last = found.end().saturating_sub(1).max(found.start());
            matched[line_of(found.start())..=line_of(last)].fill(true);
        }
    } else {
        for (index, line) in lines.iter().enumerate() {
            matched[index] = regex.is_match(line).map_err(refused)?;
        }
    }
    let mut left = options.max_count.unwrap_or(usize::MAX);
    for hit in &mut matched {
        if *hit && left == 0 {
            *hit = false;
        } else if *hit {
            left -= 1;
        }
    }
    let mut records = Vec::new();
    let mut next = 0;
    for index in (0..lines.len()).filter(|&index| matched[index]) {
        let from = index.saturating_sub(options.before).max(next);
        let to = (index + options.after).min(lines.len() - 1);
        for at in from..=to.max(index) {
            if at < next {
                continue;
            }
            records.push(Record {
                line: at + 1,
                matched: matched[at],
                lines: vec![lines[at].to_owned()],
            });
            next = at + 1;
        }
    }
    Ok(records)
}
