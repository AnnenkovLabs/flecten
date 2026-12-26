//! Splits a line into words, operators and redirections.

use super::chars::{ends_word, is_blank, is_operator, is_redirect};
use super::expansions::Lexer;
use super::{RedirectOp, ShellRedirect, ShellWord};

pub(super) enum Token {
    Word(ShellWord),
    Redirect(ShellRedirect),
    Operator(char),
    /// A command inside the word or the here-document before.
    Nested(String),
}

/// What stands next in the source, before a redirection is joined with its target.
enum Piece {
    Word {
        word: ShellWord,
        quoted: bool,
    },
    /// `strip_tabs` is the dash of `<<-`.
    Redirect {
        op: RedirectOp,
        strip_tabs: bool,
    },
    /// Two characters such as `&&` count by their first.
    Operator(char),
}

/// A here-document whose text starts after the end of the line.
struct Heredoc {
    /// Its place among the tokens.
    token: usize,
    end: String,
    strip_tabs: bool,
    /// Bash expands nothing in the text when a part of the ending word is quoted.
    quoted: bool,
}

/// The tokens of a line, and whether all of it was understood.
pub(super) fn lex(source: &str) -> (Vec<Token>, bool) {
    let mut lexer = Lexer::new(source);
    let mut tokens = Vec::new();
    let mut heredocs: Vec<Heredoc> = Vec::new();
    let mut redirect: Option<(RedirectOp, bool)> = None;
    while let Some(piece) = lexer.next_piece() {
        match (piece, redirect.take()) {
            (Piece::Word { word, quoted }, Some((op, strip_tabs))) => {
                if op == RedirectOp::Heredoc {
                    let end = word.value.clone();
                    heredocs.push(Heredoc {
                        token: tokens.len(),
                        end,
                        strip_tabs,
                        quoted,
                    });
                }
                tokens.push(Token::Redirect(ShellRedirect {
                    op,
                    target: word.value,
                    body: None,
                }));
            }
            (piece, missing) => {
                lexer.complete &= missing.is_none();
                match piece {
                    Piece::Word { word, .. } => tokens.push(Token::Word(word)),
                    Piece::Redirect { op, strip_tabs } => redirect = Some((op, strip_tabs)),
                    Piece::Operator(char) => {
                        tokens.push(Token::Operator(char));
                        if char == '\n' {
                            for heredoc in std::mem::take(&mut heredocs) {
                                let body = lexer.read_heredoc(&heredoc);
                                if let Some(Token::Redirect(of)) = tokens.get_mut(heredoc.token) {
                                    of.body = Some(body);
                                }
                            }
                        }
                    }
                }
            }
        }
        tokens.extend(lexer.nested.drain(..).map(Token::Nested));
    }
    let complete = lexer.complete && redirect.is_none() && heredocs.is_empty();
    (tokens, complete)
}

impl Lexer<'_> {
    fn next_piece(&mut self) -> Option<Piece> {
        loop {
            match self.peek(0) {
                char if is_blank(char) => self.index += 1,
                '\\' if self.peek(1) == '\n' => self.index += 2,
                '#' => self.skip_comment(),
                _ => break,
            }
        }
        if self.index == self.source.len() {
            return None;
        }
        let char = self.peek(0);
        if is_redirect(char) || (char == '&' && self.peek(1) == '>') {
            return Some(self.read_redirect());
        }
        if is_operator(char) {
            let next = self.peek(1);
            // `((` is arithmetic or two subshells, and arithmetic can run what a variable holds.
            self.complete &= (char, next) != ('(', '(');
            let is_pair = matches!((char, next), ('&', '&') | ('|', '|' | '&') | (';', ';'));
            self.index += 1 + usize::from(is_pair);
            return Some(Piece::Operator(char));
        }
        let rest = &self.source[self.index..];
        let digits = rest.len()
            - rest
                .trim_start_matches(|char: char| char.is_ascii_digit())
                .len();
        if digits > 0 && is_redirect(self.peek(digits)) {
            self.index += digits;
            return Some(self.read_redirect());
        }
        let (word, quoted) = self.read_word();
        Some(Piece::Word { word, quoted })
    }

    fn read_redirect(&mut self) -> Piece {
        let rest = &self.source[self.index..];
        let (text, op) = [
            ("<<<", RedirectOp::HereString),
            ("<<", RedirectOp::Heredoc),
            ("<&", RedirectOp::DuplicateInput),
            ("<>", RedirectOp::ReadWrite),
            ("<", RedirectOp::Read),
            (">>", RedirectOp::Append),
            (">&", RedirectOp::DuplicateOutput),
            (">|", RedirectOp::Clobber),
            (">", RedirectOp::Write),
            ("&>>", RedirectOp::AppendBoth),
        ]
        .into_iter()
        .find(|(text, _)| rest.starts_with(text))
        .unwrap_or(("&>", RedirectOp::WriteBoth));
        self.index += text.len();
        let strip_tabs = op == RedirectOp::Heredoc && self.peek(0) == '-';
        self.index += usize::from(strip_tabs);
        Piece::Redirect { op, strip_tabs }
    }

    /// Reads the text of a here-document, which is data for its command, and finds the commands
    /// bash runs while it fills the text in.
    fn read_heredoc(&mut self, heredoc: &Heredoc) -> String {
        let start = self.index;
        while self.index < self.source.len() {
            let rest = &self.source[self.index..];
            let from = self.index;
            let line = rest.split('\n').next().unwrap_or(rest);
            self.index += (line.len() + 1).min(rest.len());
            let line = if heredoc.strip_tabs {
                line.trim_start_matches('\t')
            } else {
                line
            };
            if line == heredoc.end {
                return self.heredoc_body(start, from, heredoc.quoted);
            }
        }
        self.complete = false;
        self.heredoc_body(start, self.source.len(), heredoc.quoted)
    }

    fn heredoc_body(&mut self, start: usize, end: usize, quoted: bool) -> String {
        let body = &self.source[start..end];
        if !quoted {
            self.scan_quoted(body);
        }
        body.to_owned()
    }

    /// The next word and whether a part of it is quoted.
    fn read_word(&mut self) -> (ShellWord, bool) {
        let mut word = ShellWord::default();
        let mut quoted = false;
        let mut in_double = false;
        // Open `${`: blanks, operators and `#` inside it belong to the word.
        let mut parameters = 0;
        let mut brace = false;
        let mut list = false;
        let tilde = self.peek(0) == '~';
        while self.index < self.source.len() {
            let char = self.peek(0);
            let next = self.peek(1);
            if in_double {
                match char {
                    '"' => {
                        in_double = false;
                        self.index += 1;
                    }
                    '\\' => {
                        self.index += 1;
                        if !matches!(next, '$' | '`' | '"' | '\\' | '\n') {
                            word.value.push('\\');
                        }
                        word.value.extend(self.bump().filter(|char| *char != '\n'));
                    }
                    '$' => self.read_dollar(&mut word),
                    '`' => {
                        self.index += 1;
                        self.read_backticks(&mut word);
                    }
                    _ => word.value.extend(self.bump()),
                }
                continue;
            }
            if parameters > 0 && is_redirect(char) && next == '(' {
                // Bash also runs `<(cmd)` inside `${...}`, where it is no redirection of its own.
                self.index += 2;
                let command = self.read_substitution(')');
                self.nested.push(command);
                self.complete = false;
                word.value.push_str(&format!("{char}(...)"));
                word.expands = true;
                continue;
            }
            if ends_word(char) && parameters == 0 {
                break;
            }
            match char {
                '\'' => {
                    quoted = true;
                    self.index += 1;
                    self.read_single(&mut word);
                }
                '"' => {
                    quoted = true;
                    in_double = true;
                    self.index += 1;
                }
                '\\' => {
                    quoted = true;
                    self.index += 1;
                    word.value.extend(self.bump().filter(|char| *char != '\n'));
                }
                '$' if next == '\'' => {
                    quoted = true;
                    self.index += 2;
                    self.read_ansi(&mut word);
                }
                '$' => {
                    let from = self.index;
                    self.read_dollar(&mut word);
                    if self.index == from + 1 && next == '{' {
                        parameters += 1;
                    }
                }
                '`' => {
                    self.index += 1;
                    self.read_backticks(&mut word);
                }
                _ => {
                    if char == '}' && parameters > 0 {
                        parameters -= 1;
                    }
                    brace |= char == '{';
                    list |= char == ',' || (char == '.' && next == '.');
                    word.glob |= matches!(char, '*' | '?' | '[');
                    word.value.extend(self.bump());
                }
            }
        }
        self.complete &= !in_double && parameters == 0;
        word.home = tilde && !word.expands && (word.value == "~" || word.value.starts_with("~/"));
        // Brace expansion, `{-o,x}`: the words bash passes on are not the ones written.
        word.expands |= tilde || (brace && list);
        word.home &= !(brace && list);
        (word, quoted)
    }

    fn read_single(&mut self, word: &mut ShellWord) {
        let rest = &self.source[self.index..];
        let length = rest.find('\'').unwrap_or(rest.len());
        word.value.push_str(&rest[..length]);
        self.complete &= length < rest.len();
        self.index += (length + 1).min(rest.len());
    }

    /// `$'...'` has backslash escapes, so `\'` does not close it. Its value is not worked out.
    fn read_ansi(&mut self, word: &mut ShellWord) {
        word.expands = true;
        loop {
            match self.bump() {
                Some('\'') => return,
                Some('\\') => {
                    let escaped = self.bump();
                    if !matches!(escaped, Some('\'' | '"' | '\\')) {
                        word.value.push('\\');
                    }
                    word.value.extend(escaped);
                }
                Some(char) => word.value.push(char),
                None => {
                    self.complete = false;
                    return;
                }
            }
        }
    }
}
