/// The end of the output of a job.
pub(super) struct JobLog {
    text: String,
    limit: usize,
    /// Bytes that are gone from its start.
    pub dropped: u64,
}

impl JobLog {
    pub fn new(limit: usize) -> Self {
        Self {
            text: String::new(),
            limit,
            dropped: 0,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Past the limit the start goes, up to the next line when one begins nearby.
    pub fn push(&mut self, text: &str) {
        const MAX_PARTIAL_LINE: usize = 512;
        self.text.push_str(text);
        let Some(mut start) = self.text.len().checked_sub(self.limit).filter(|&at| at > 0) else {
            return;
        };
        let rest = &self.text.as_bytes()[start..];
        let near = &rest[..rest.len().min(MAX_PARTIAL_LINE)];
        if let Some(line_end) = near.iter().position(|&byte| byte == b'\n') {
            start += line_end + 1;
        }
        while !self.text.is_char_boundary(start) {
            start += 1;
        }
        self.text.drain(..start);
        self.dropped += start as u64;
    }

    /// Puts the checked output in the place of what was collected.
    pub fn replace(&mut self, text: String) {
        self.text = text;
    }
}

#[cfg(test)]
mod tests {
    use super::JobLog;

    #[test]
    fn keeps_the_end_from_a_whole_line() {
        let mut log = JobLog::new(10);
        log.push("one\ntwo\n");
        assert_eq!((log.text(), log.dropped), ("one\ntwo\n", 0));
        log.push("three\n");
        assert_eq!((log.text(), log.dropped), ("three\n", 8));
        log.push("four");
        assert_eq!((log.text(), log.dropped), ("three\nfour", 8));
    }

    #[test]
    fn cuts_a_long_line_between_characters() {
        let mut log = JobLog::new(5);
        log.push("\u{e9}\u{e9}\u{e9}\u{e9}");
        assert_eq!((log.text(), log.dropped), ("\u{e9}\u{e9}", 4));
    }
}
