//! Literal search over the bounded, redacted files of the project.

use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use fl_base::{BoxFuture, Error, Result, utf16};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ignore::is_excluded_from_search;
use crate::index::list_wanted;
use crate::preview::preview_file;

const MAX_MATCHES: usize = 500;
const SEARCH_TIME: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SearchOptions {
    pub query: String,
    #[serde(default)]
    pub case_sensitive: bool,
    #[serde(default)]
    pub whole_word: bool,
    #[serde(default)]
    pub include: String,
}

impl SearchOptions {
    pub fn check(&self) -> Result<()> {
        if self.query.is_empty() || self.query.chars().count() > 1000 {
            return Err(Error::invalid("The search needs 1 to 1000 characters."));
        }
        if self.include.chars().count() > 1000 {
            return Err(Error::invalid("The path filter is too long."));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkspaceMatch {
    pub path: String,
    /// From 1.
    pub line: usize,
    /// From 1, in UTF-16 units.
    pub column: usize,
    /// The match and what is around it.
    pub text: String,
    /// In UTF-16 units.
    pub length: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub matches: Vec<WorkspaceMatch>,
    pub limited: bool,
    pub files_searched: usize,
}

fn is_word(char: Option<char>) -> bool {
    char.is_some_and(|char| {
        !char.to_lowercase().eq(char.to_uppercase()) || char.is_ascii_digit() || char == '_'
    })
}

/// Byte ranges of the matches in `text`, none overlapping.
pub(crate) fn literal_matches(text: &str, options: &SearchOptions) -> Vec<Range<usize>> {
    let mut lowered = String::new();
    // Where each byte of the lowered text starts in the original, when a character starts there.
    let mut origins = Vec::new();
    let (haystack, query) = if options.case_sensitive {
        (text, options.query.clone())
    } else {
        for (at, char) in text.char_indices() {
            let start = lowered.len();
            lowered.extend(char.to_lowercase());
            origins.resize(lowered.len(), None);
            origins[start] = Some(at);
        }
        origins.push(Some(text.len()));
        let query = options.query.chars().flat_map(char::to_lowercase).collect();
        (lowered.as_str(), query)
    };
    let original = |at: usize| {
        if options.case_sensitive {
            Some(at)
        } else {
            origins[at]
        }
    };
    haystack
        .match_indices(query.as_str())
        .filter_map(|(at, found)| Some(original(at)?..original(at + found.len())?))
        .filter(|range| {
            !options.whole_word
                || !(is_word(text[..range.start].chars().next_back())
                    || is_word(text[range.end..].chars().next()))
        })
        .collect()
}

pub(crate) async fn search(cwd: PathBuf, options: &SearchOptions) -> Result<SearchResult> {
    let deadline = Instant::now() + SEARCH_TIME;
    let include = options.include.to_lowercase();
    let wanted =
        move |path: &str| !is_excluded_from_search(path) && path.to_lowercase().contains(&include);
    let index = list_wanted(cwd.clone(), std::sync::Arc::new(wanted)).await?;
    let mut result = SearchResult {
        matches: Vec::new(),
        limited: index.limited,
        files_searched: 0,
    };
    // ponytail: a bounded scan of the file index; larger workspaces need an indexed search.
    for path in index.files {
        if Instant::now() > deadline || result.matches.len() >= MAX_MATCHES {
            result.limited = true;
            break;
        }
        let Ok(file) = preview_file(cwd.clone(), path.clone()).await else {
            continue;
        };
        if file.binary {
            continue;
        }
        result.files_searched += 1;
        result.limited |= file.truncated;
        'lines: for (number, line) in file.text.split('\n').enumerate() {
            for range in literal_matches(line, options) {
                let from = utf16::units_before(line, range.start);
                let to = from + utf16::len(&line[range]);
                result.matches.push(WorkspaceMatch {
                    path: path.clone(),
                    line: number + 1,
                    column: from + 1,
                    text: utf16::slice(line, from.saturating_sub(60), to + 140).to_owned(),
                    length: to - from,
                });
                if result.matches.len() >= MAX_MATCHES {
                    result.limited = true;
                    break 'lines;
                }
            }
        }
    }
    Ok(result)
}

/// Runs `{query, caseSensitive?, wholeWord?, include?}`.
pub fn search_workspace(cwd: PathBuf, input: Value) -> BoxFuture<'static, Result<SearchResult>> {
    Box::pin(async move {
        let options: SearchOptions = crate::command(input, "search")?;
        options.check()?;
        search(cwd, &options).await
    })
}
