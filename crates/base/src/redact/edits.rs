use std::borrow::Cow;
use std::ops::Range;

/// A text with replaced parts, given from left to right.
pub(super) struct Edits<'a> {
    text: &'a str,
    output: String,
    copied: usize,
}

impl<'a> Edits<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            output: String::new(),
            copied: 0,
        }
    }

    pub fn replace(&mut self, range: Range<usize>, with: &str) {
        if &self.text[range.clone()] != with {
            self.output.push_str(&self.text[self.copied..range.start]);
            self.output.push_str(with);
            self.copied = range.end;
        }
    }

    pub fn finish(mut self) -> Cow<'a, str> {
        if self.copied == 0 {
            return Cow::Borrowed(self.text);
        }
        self.output.push_str(&self.text[self.copied..]);
        Cow::Owned(self.output)
    }
}
