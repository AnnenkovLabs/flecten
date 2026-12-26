//! A path glob: `*` stays inside one name, `**` crosses folders, a leading `!` negates.

use fl_base::{Error, Result};
use globset::{GlobBuilder, GlobMatcher};

pub(crate) struct PathGlob {
    matcher: GlobMatcher,
    negated: bool,
}

impl PathGlob {
    pub fn new(pattern: &str) -> Result<Self> {
        let (negated, pattern) = match pattern.strip_prefix('!') {
            Some(rest) => (true, rest),
            None => (false, pattern),
        };
        let glob = GlobBuilder::new(pattern)
            .literal_separator(true)
            .backslash_escape(true)
            .build()
            .map_err(|error| Error::invalid(format!("Invalid glob pattern: {error}")))?;
        Ok(Self {
            matcher: glob.compile_matcher(),
            negated,
        })
    }

    /// A pattern without `/` matches at any depth.
    pub fn any_depth(pattern: &str) -> Result<Self> {
        if pattern.contains('/') {
            Self::new(pattern)
        } else {
            Self::new(&format!("**/{pattern}"))
        }
    }

    pub fn matches(&self, path: &str) -> bool {
        self.matcher.is_match(path) != self.negated
    }
}
