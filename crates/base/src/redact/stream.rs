use super::assignment::{Assignment, assignment, is_bearer};
use super::known::KnownSecrets;
use super::mask::{MASK, PEM_MASK, is_sensitive_key};
use crate::strings::is_space;

/// A word of this size is given out in parts, so any text needs only bounded memory.
const BUFFER_LIMIT: usize = 8192;
/// The least that stays back of such a word, in case a credential goes on after it.
const MIN_OVERLAP: usize = 256;
const MAX_PEM_HEADER: usize = 256;
const PEM_BEGIN: &str = "-----BEGIN";

/// What the next word is.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Next {
    #[default]
    Ordinary,
    /// The word before was the name of a credential: a `:` or `=` may follow.
    Delimiter,
    /// The value of a credential, up to its closing quote or the end of the line.
    Value(Option<char>),
    /// One word with a token.
    Bearer,
}

/// Masks output while it arrives. Only the word that is not complete yet is held back, so a
/// credential never leaves in two halves.
pub struct RedactionStream {
    secrets: KnownSecrets,
    overlap: usize,
    pending: String,
    next: Next,
    /// The rest of the word is not shown: its first part is already masked.
    suppressed: bool,
    in_pem: bool,
    pem_ends: bool,
    pem_header: String,
}

impl RedactionStream {
    /// Masks `known` and every registered secret, also those registered later.
    pub fn new(known: &[String]) -> Self {
        Self {
            secrets: KnownSecrets::new(known),
            overlap: MIN_OVERLAP,
            pending: String::new(),
            next: Next::Ordinary,
            suppressed: false,
            in_pem: false,
            pem_ends: false,
            pem_header: String::new(),
        }
    }

    /// Takes the next piece and gives what can be shown already.
    pub fn push(&mut self, text: &str) -> String {
        let text = self.secrets.push(text);
        self.overlap = self.secrets.longest().max(MIN_OVERLAP);
        self.scan(&text)
    }

    /// Gives the rest. The stream can be used for another text afterwards.
    pub fn finish(&mut self) -> String {
        let text = self.secrets.finish();
        let mut output = self.scan(&text);
        output.push_str(&self.word());
        if !self.pem_header.is_empty() {
            output.push_str(PEM_MASK);
        }
        self.pem_header.clear();
        self.next = Next::Ordinary;
        self.suppressed = false;
        self.in_pem = false;
        self.pem_ends = false;
        output
    }

    fn scan(&mut self, text: &str) -> String {
        let limit = BUFFER_LIMIT + self.overlap;
        let mut output = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(first) = rest.chars().next() {
            if is_space(first) {
                rest = &rest[first.len_utf8()..];
                output.push_str(&self.word());
                self.space(first, &mut output);
                continue;
            }
            let room = limit.saturating_sub(self.pending.len()).max(1);
            let window = &rest[..rest.ceil_char_boundary(room)];
            let end = window.find(is_space).unwrap_or(window.len());
            self.pending.push_str(&window[..end]);
            rest = &rest[end..];
            if self.pending.len() >= limit {
                self.drain_long_word(&mut output);
            }
        }
        output
    }

    fn space(&mut self, char: char, output: &mut String) {
        if !self.pem_header.is_empty() {
            self.pem_header.push(char);
            if self.pem_header.len() >= MAX_PEM_HEADER {
                self.open_pem(output);
            }
        } else if !self.in_pem {
            output.push(char);
        }
        if matches!(char, '\n' | '\r') && !self.in_pem {
            self.next = Next::Ordinary;
        }
    }

    fn open_pem(&mut self, output: &mut String) {
        self.pem_header.clear();
        self.in_pem = true;
        output.push_str(PEM_MASK);
    }

    fn drain_long_word(&mut self, output: &mut String) {
        let tail = self
            .pending
            .floor_char_boundary(self.pending.len() - self.overlap);
        if !self.pem_header.is_empty() {
            self.open_pem(output);
        }
        if self.in_pem || self.suppressed {
            self.suppressed = true;
        } else if matches!(self.next, Next::Value(_) | Next::Bearer) {
            output.push_str(MASK);
            self.suppressed = true;
        } else {
            let assigned = assignment(&self.pending);
            if assigned.is_none() && self.secrets.redactor().string(&self.pending) == self.pending {
                output.push_str(&self.pending[..tail]);
            } else {
                self.expect_rest_of(assigned.as_ref());
                output.push_str(MASK);
                self.suppressed = true;
            }
        }
        self.pending.drain(..tail);
    }

    fn expect_rest_of(&mut self, assigned: Option<&Assignment>) {
        if let Some(assigned) = assigned.filter(|assigned| !assigned.is_closed) {
            self.next = Next::Value(assigned.quote);
        }
    }

    /// Ends the pending word and gives what may be shown of it.
    fn word(&mut self) -> String {
        let token = std::mem::take(&mut self.pending);
        if token.is_empty() {
            return token;
        }
        if self.in_pem {
            self.suppressed = false;
            return self.pem_word(&token);
        }
        if !self.pem_header.is_empty() {
            return self.pem_header_word(&token);
        }
        if let Some(before) = token
            .strip_suffix(PEM_BEGIN)
            .filter(|text| self.opens_pem(text))
        {
            self.pem_header.push_str(PEM_BEGIN);
            return self.secrets.redactor().string(before).into_owned();
        }
        if std::mem::take(&mut self.suppressed) {
            self.end_value(&token);
            return String::new();
        }
        match self.next {
            Next::Value(None) if token.starts_with(['"', '\'']) => {
                let quote = token.chars().next();
                let is_closed = quote.is_some_and(|quote| token[1..].contains(quote));
                self.next = if is_closed {
                    Next::Ordinary
                } else {
                    Next::Value(quote)
                };
                return MASK.to_owned();
            }
            Next::Value(_) | Next::Bearer => {
                self.end_value(&token);
                return MASK.to_owned();
            }
            Next::Delimiter if token.starts_with([':', '=']) => {
                self.next = Next::Value(None);
                let value = if token.len() > 1 { MASK } else { "" };
                return format!("{}{value}", &token[..1]);
            }
            Next::Delimiter | Next::Ordinary => self.next = Next::Ordinary,
        }
        self.ordinary_word(&token)
    }

    fn ordinary_word(&mut self, token: &str) -> String {
        let assigned = assignment(token);
        if is_bearer(token) {
            self.next = Next::Bearer;
        } else if assigned.is_none() && is_sensitive_key(token) {
            self.next = Next::Delimiter;
        } else {
            self.expect_rest_of(assigned.as_ref());
        }
        match assigned.map(|assigned| assigned.value) {
            Some(value) if value < token.len() => format!("{}{MASK}", &token[..value]),
            _ => self.secrets.redactor().string(token).into_owned(),
        }
    }

    /// A value ends with its closing quote, a bearer token with its word.
    fn end_value(&mut self, token: &str) {
        let ends = match self.next {
            Next::Value(quote) => quote.is_some_and(|quote| token.contains(quote)),
            Next::Bearer => true,
            Next::Ordinary | Next::Delimiter => false,
        };
        if ends {
            self.next = Next::Ordinary;
        }
    }

    /// The marker opens a block at the start of a word, or after a quote or the like that is no
    /// value of a credential: that one is masked up to its own end.
    fn opens_pem(&self, before: &str) -> bool {
        let is_ordinary = matches!(self.next, Next::Ordinary | Next::Delimiter) && !self.suppressed;
        before.is_empty() || (is_ordinary && assignment(before).is_none())
    }

    fn pem_header_word(&mut self, token: &str) -> String {
        self.pem_header.push_str(token);
        let Some(end) = self.pem_header[PEM_BEGIN.len()..].find("-----") else {
            let mut output = String::new();
            if self.pem_header.len() >= MAX_PEM_HEADER {
                self.open_pem(&mut output);
            }
            return output;
        };
        let header = std::mem::take(&mut self.pem_header);
        let (label, body) = header.split_at(PEM_BEGIN.len() + end + 5);
        // Code that only names the marker closes its quote right behind it.
        let is_named = body.starts_with(|char: char| char != '\\' && !char.is_ascii_alphanumeric());
        if is_named || !label.ends_with("PRIVATE KEY-----") {
            return self.secrets.redactor().string(&header).into_owned();
        }
        self.in_pem = true;
        PEM_MASK.to_owned() + &self.pem_word(body)
    }

    /// The block ends with `-----END … KEY-----`; what stands right behind it is ordinary again.
    fn pem_word(&mut self, token: &str) -> String {
        if token.ends_with("-----END") {
            self.pem_ends = true;
        } else if self.pem_ends
            && let Some((_, after)) = token.split_once("KEY-----")
        {
            self.in_pem = false;
            self.pem_ends = false;
            return self.secrets.redactor().string(after).into_owned();
        }
        String::new()
    }
}
