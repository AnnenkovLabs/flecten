use fl_base::utf16;

/// UTF-16 units kept at most.
const MAX_UNITS: usize = 2 * 1024 * 1024;

/// The end of the output of a terminal with its control sequences.
pub(super) struct OutputBuffer {
    text: String,
    /// Length of the text in UTF-16 units.
    units: usize,
    line_breaks: usize,
    max_lines: usize,
    max_units: usize,
    /// Units that went before the text.
    gone: u64,
    dropped_lines: u64,
}

impl OutputBuffer {
    pub fn new(max_lines: usize) -> Self {
        Self {
            text: String::new(),
            units: 0,
            line_breaks: 0,
            max_lines,
            max_units: MAX_UNITS,
            gone: 0,
            dropped_lines: 0,
        }
    }

    pub fn push(&mut self, text: &str) {
        self.text.push_str(text);
        self.units += utf16::len(text);
        self.line_breaks += count_breaks(text);
        let lines = self.line_breaks + usize::from(!self.text.is_empty());
        if let Some(excess) = lines.checked_sub(self.max_lines).filter(|&lines| lines > 0) {
            let end = self
                .text
                .match_indices('\n')
                .nth(excess - 1)
                .map_or(self.text.len(), |(at, _)| at + 1);
            self.cut(end);
            self.dropped_lines += excess as u64;
        }
        if self.units > self.max_units {
            let end = utf16::byte_index(&self.text, self.units - self.max_units);
            let lines = self.cut(end);
            self.dropped_lines += lines.max(1) as u64;
        }
    }

    /// Removes the text before `end` and tells how many line breaks went with it.
    fn cut(&mut self, end: usize) -> usize {
        let removed = &self.text[..end];
        let (units, breaks) = (utf16::len(removed), count_breaks(removed));
        self.text.drain(..end);
        self.units -= units;
        self.line_breaks -= breaks;
        self.gone += units as u64;
        breaks
    }

    /// Position of the end in UTF-16 units since the start of the terminal.
    pub fn cursor(&self) -> u64 {
        self.gone + self.units as u64
    }

    /// The text after a position, as far as it is still there.
    pub fn since(&self, cursor: u64) -> &str {
        let start = cursor.saturating_sub(self.gone);
        let start = usize::try_from(start).unwrap_or(usize::MAX).min(self.units);
        &self.text[utf16::byte_index(&self.text, start)..]
    }

    pub fn dropped_lines(&self) -> u64 {
        self.dropped_lines
    }

    /// What stands in the place of the lines that are gone.
    pub fn marker(&self) -> Option<String> {
        let lines = self.dropped_lines;
        (lines > 0)
            .then(|| format!("[... terminal output truncated: {lines} earlier lines omitted ...]"))
    }

    /// The text below the marker.
    pub fn marked(&self) -> String {
        match self.marker() {
            Some(marker) => format!("{marker}\n{}", self.text),
            None => self.text.clone(),
        }
    }
}

fn count_breaks(text: &str) -> usize {
    text.bytes().filter(|&byte| byte == b'\n').count()
}

#[cfg(test)]
mod tests {
    use super::OutputBuffer;

    #[test]
    fn keeps_the_last_lines_and_counts_the_rest() {
        let mut buffer = OutputBuffer::new(3);
        buffer.push("1\n2\n3");
        assert_eq!(
            (buffer.marked().as_str(), buffer.marker()),
            ("1\n2\n3", None)
        );
        buffer.push("\n4\n");
        assert_eq!(
            buffer.marked(),
            "[... terminal output truncated: 2 earlier lines omitted ...]\n3\n4\n"
        );
        assert_eq!(buffer.dropped_lines(), 2);
    }

    #[test]
    fn a_position_counts_utf16_units_and_survives_a_cut() {
        let mut buffer = OutputBuffer::new(2);
        buffer.push("\u{1f600}a\n");
        let cursor = buffer.cursor();
        assert_eq!(cursor, 4);
        buffer.push("b");
        assert_eq!(buffer.since(cursor), "b");
        buffer.push("\nc\nd");
        assert_eq!(buffer.since(0), "c\nd");
        assert_eq!(buffer.since(cursor), "c\nd");
        assert_eq!(buffer.since(buffer.cursor()), "");
        assert_eq!(buffer.since(u64::MAX), "");
    }

    #[test]
    fn a_long_line_is_cut_by_its_length() {
        let mut buffer = OutputBuffer::new(10);
        buffer.max_units = 5;
        buffer.push("abc\ndefg");
        assert_eq!(buffer.since(0), "\ndefg");
        assert_eq!(buffer.dropped_lines(), 1);
        buffer.push("hi");
        assert_eq!(buffer.since(0), "efghi");
        assert_eq!(buffer.dropped_lines(), 2);
    }
}
