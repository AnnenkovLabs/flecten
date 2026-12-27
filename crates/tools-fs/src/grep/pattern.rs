//! The pattern of a search: the fast engine, or a backtracking one for look-around and
//! backreferences.

use fl_base::{Error, Result};
use grep_regex::{ErrorKind, RegexMatcher, RegexMatcherBuilder};

pub(super) struct PatternOptions {
    pub literal: bool,
    pub case_insensitive: bool,
    pub multiline: bool,
}

pub(super) enum Pattern {
    Fast(RegexMatcher),
    Backtracking(Box<fancy_regex::Regex>),
}

impl Pattern {
    pub fn new(pattern: &str, options: &PatternOptions) -> Result<Self> {
        let mut builder = RegexMatcherBuilder::new();
        builder
            .case_insensitive(options.case_insensitive)
            .fixed_strings(options.literal)
            .multi_line(true);
        if options.multiline {
            builder.dot_matches_new_line(true);
        } else {
            // `$` then also stands before the `\r` of a Windows line end.
            builder.crlf(true).line_terminator(Some(b'\n'));
        }
        let error = match builder.build(pattern) {
            Ok(matcher) => return Ok(Self::Fast(matcher)),
            Err(error) => error,
        };
        let refused = || Error::invalid(format!("rg: {error}"));
        if options.literal || !matches!(error.kind(), ErrorKind::Regex(_)) {
            return Err(refused());
        }
        let mut flags = String::from("(?m");
        if options.case_insensitive {
            flags.push('i');
        }
        if options.multiline {
            flags.push('s');
        }
        fancy_regex::Regex::new(&format!("{flags}){pattern}"))
            .map(|regex| Self::Backtracking(Box::new(regex)))
            .map_err(|_| refused())
    }
}
