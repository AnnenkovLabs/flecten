/// Decodes UTF-8 that arrives in pieces: a character split between two pieces stays whole.
#[derive(Default)]
pub struct Utf8Decoder {
    pending: Vec<u8>,
    skips_mark: bool,
}

impl Utf8Decoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Leaves out a byte order mark at the start, which Windows shells write before their output.
    pub fn without_mark() -> Self {
        Self {
            skips_mark: true,
            ..Self::default()
        }
    }

    /// The text that is complete so far. Bytes that are not UTF-8 become U+FFFD.
    pub fn push(&mut self, bytes: &[u8]) -> String {
        let mut joined = std::mem::take(&mut self.pending);
        joined.extend_from_slice(bytes);
        let keep = joined.len() - unfinished(&joined);
        self.pending = joined.split_off(keep);
        let mut text = super::lossy(joined);
        if !text.is_empty() && std::mem::take(&mut self.skips_mark) && text.starts_with('\u{feff}')
        {
            text.remove(0);
        }
        text
    }

    /// What is left of a character that never became complete.
    pub fn finish(&mut self) -> String {
        super::lossy(std::mem::take(&mut self.pending))
    }
}

/// The length of a valid but incomplete character at the end of `bytes`.
fn unfinished(bytes: &[u8]) -> usize {
    let start = bytes.len().saturating_sub(3);
    let Some(offset) = bytes[start..].iter().rposition(|byte| byte & 0xc0 != 0x80) else {
        return 0;
    };
    let tail = &bytes[start + offset..];
    match std::str::from_utf8(tail) {
        Err(error) if error.valid_up_to() == 0 && error.error_len().is_none() => tail.len(),
        _ => 0,
    }
}
