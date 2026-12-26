//! A run of neighbouring lines of one file, which is ranked and shown as one.

/// Lines longer than this are cut in results.
const MAX_LINE: usize = 500;

#[derive(Clone)]
pub(super) struct Line {
    pub number: usize,
    pub matched: bool,
    pub text: String,
}

#[derive(Clone)]
pub(super) struct Block {
    /// As the model sees it.
    pub path: String,
    pub matches: usize,
    pub lines: Vec<Line>,
}

pub(super) fn shown(text: &str) -> String {
    if fl_base::utf16::len(text) > MAX_LINE {
        format!("{}... [truncated]", fl_base::utf16::head(text, MAX_LINE))
    } else {
        text.to_owned()
    }
}

impl Block {
    pub fn first_line(&self) -> usize {
        self.lines.first().map_or(1, |line| line.number)
    }
}
