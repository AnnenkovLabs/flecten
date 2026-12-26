//! The closing block by which a reply says the goal is met.

use fl_base::strings::{is_space, trim};

/// A reply with its closing block taken off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionSignal {
    pub text: String,
    pub summary: String,
    pub complete: bool,
}

fn is_word(char: Option<char>) -> bool {
    char.is_some_and(|c| c.is_alphanumeric() || c == '_')
}

/// A run of three or more backticks or tildes.
fn fence_at(text: &str) -> Option<(char, usize)> {
    let char = text.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let length = text.len() - text.trim_start_matches(char).len();
    (length >= 3).then_some((char, length))
}

fn is_blockquote_line(text: &str, index: usize) -> bool {
    let start = text[..index].rfind('\n').map_or(0, |at| at + 1);
    text[start..]
        .trim_start_matches([' ', '\t'])
        .starts_with('>')
}

/// Whether the text at `target` is prose: not in a quote, a fence or a blockquote.
fn is_plain_at(text: &str, target: usize) -> bool {
    if is_blockquote_line(text, target) {
        return false;
    }
    let mut fence: Option<(char, usize)> = None;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut line_start = true;
    let mut index = 0;
    while index < target {
        let Some(char) = text[index..].chars().next() else {
            break;
        };
        let here = index;
        index += char.len_utf8();
        if let Some((mark, length)) = fence {
            if line_start
                && let Some((found, count)) = fence_at(&text[here..])
                && found == mark
                && count >= length
            {
                fence = None;
                index = here + count;
                line_start = false;
                continue;
            }
            if char == '\n' {
                line_start = true;
            } else if !matches!(char, ' ' | '\t') {
                line_start = false;
            }
            continue;
        }
        if char == '\n' {
            line_start = true;
            quote = None;
            escaped = false;
            continue;
        }
        if line_start && matches!(char, ' ' | '\t') {
            continue;
        }
        if line_start {
            line_start = false;
            if quote.is_none()
                && let Some(found) = fence_at(&text[here..])
            {
                fence = Some(found);
                index = here + found.1;
                continue;
            }
        }
        let after_word = || is_word(text[..here].chars().next_back());
        match quote {
            None => {
                quote = match char {
                    '"' | '`' => Some(char),
                    '\'' if !after_word() => Some('\''),
                    '“' => Some('”'),
                    '«' => Some('»'),
                    '‘' if !after_word() => Some('’'),
                    _ => None,
                };
            }
            Some(open @ ('"' | '\'')) => {
                if escaped {
                    escaped = false;
                } else if char == '\\' {
                    escaped = true;
                } else if char == open && !(open == '\'' && is_word(text[index..].chars().next())) {
                    quote = None;
                }
            }
            Some(close) => {
                if char == close {
                    quote = None;
                }
            }
        }
    }
    fence.is_none() && quote.is_none()
}

/// Where the tag that `close` at `close_start` ends was opened, counting nested pairs.
fn matching_open(text: &str, open: &str, close: &str, close_start: usize) -> Option<usize> {
    let mut depth = 0;
    let mut index = close_start;
    while index > 0 {
        let before = &text.as_bytes()[..index];
        let last = |tag: &str| before.windows(tag.len()).rposition(|w| w == tag.as_bytes());
        let previous_open = last(open)?;
        match last(close) {
            Some(previous_close) if previous_close > previous_open => {
                depth += 1;
                index = previous_close;
            }
            _ if depth == 0 => return Some(previous_open),
            _ => {
                depth -= 1;
                index = previous_open;
            }
        }
    }
    None
}

/// Reads a trailing `<complete>` or `<summary>` block; anything else leaves the reply as it is.
pub fn parse_completion_signal(input: &str) -> CompletionSignal {
    let trimmed = input.trim_end_matches(is_space);
    let tags = [("<complete>", "</complete>"), ("<summary>", "</summary>")];
    let found = tags.iter().find_map(|(open, close)| {
        let body = trimmed.strip_suffix(close)?;
        let close_start = body.len();
        let open_start = matching_open(trimmed, open, close, close_start)?;
        let body_start = open_start + open.len();
        let plain = is_plain_at(trimmed, open_start) && is_plain_at(trimmed, close_start);
        (body_start <= close_start && plain).then_some((open_start, body_start, close_start))
    });
    match found {
        Some((open_start, body_start, close_start)) => CompletionSignal {
            text: trimmed[..open_start].trim_end_matches(is_space).to_owned(),
            summary: trim(&trimmed[body_start..close_start]).to_owned(),
            complete: true,
        },
        None => CompletionSignal {
            text: input.to_owned(),
            summary: String::new(),
            complete: false,
        },
    }
}
