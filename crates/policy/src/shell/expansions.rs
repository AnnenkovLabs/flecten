//! Everything that is read after `$` or a backtick.

use super::ShellWord;
use super::chars::{ends_word, is_blank, is_name_start, is_plain_parameter};

/// Deeper nesting is not followed, so that a line cannot exhaust the stack.
pub(super) const MAX_DEPTH: usize = 32;

/// A place in a line and what was found on the way there.
pub(super) struct Lexer<'a> {
    pub source: &'a str,
    pub index: usize,
    /// Commands in substitutions, still to be parsed.
    pub nested: Vec<String>,
    /// False once the line was not understood for certain.
    pub complete: bool,
    depth: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Quote {
    None,
    Single,
    Double,
    /// `$'...'`, where a backslash escapes.
    Ansi,
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a str) -> Self {
        Self {
            source,
            index: 0,
            nested: Vec::new(),
            complete: true,
            depth: 0,
        }
    }

    /// The character `offset` bytes ahead when it is ASCII; NUL at the end.
    pub fn peek(&self, offset: usize) -> char {
        let byte = self.source.as_bytes().get(self.index + offset);
        byte.filter(|byte| byte.is_ascii())
            .map_or('\0', |byte| char::from(*byte))
    }

    /// Moves past the next character.
    pub fn bump(&mut self) -> Option<char> {
        let char = self.source[self.index..].chars().next()?;
        self.index += char.len_utf8();
        Some(char)
    }

    /// Moves past the character after a backslash and adds both.
    fn escape(&mut self, text: &mut String) {
        text.push('\\');
        text.extend(self.bump());
    }

    /// Reads the content of `$( ... )`, a backtick pair or `${ ...; }` up to `closer`, with its
    /// quotes, comments and nesting. The content is parsed again as a line of its own.
    pub fn read_substitution(&mut self, closer: char) -> String {
        if self.depth == MAX_DEPTH {
            self.complete = false;
            let text = self.source[self.index..].to_owned();
            self.index = self.source.len();
            return text;
        }
        self.depth += 1;
        let text = self.substitution(closer);
        self.depth -= 1;
        text
    }

    fn substitution(&mut self, closer: char) -> String {
        let opener = if closer == ')' { '(' } else { '{' };
        let mut depth = 1;
        let mut parameters = 0;
        let mut text = String::new();
        let mut quote = Quote::None;
        let mut word_start = true;
        let mut has_case = false;
        loop {
            let from = self.index;
            let Some(char) = self.bump() else { break };
            let next = self.peek(0);
            if quote == Quote::Single {
                if char == '\'' {
                    quote = Quote::None;
                }
                text.push(char);
                continue;
            }
            if char == '\\' {
                // Inside backticks bash drops these backslashes before it reads the command.
                if closer == '`' && matches!(next, '$' | '`' | '\\') {
                    text.extend(self.bump());
                } else {
                    self.escape(&mut text);
                }
                word_start = false;
                continue;
            }
            if quote == Quote::Ansi {
                if char == '\'' {
                    quote = Quote::None;
                }
                text.push(char);
                continue;
            }
            let substitutes = char == '`' || (quote == Quote::Double && char == '$' && next == '(');
            if closer != '`' && substitutes {
                // A nested substitution has quotes of its own: take it whole.
                if char == '$' {
                    self.index += 1;
                }
                self.read_substitution(if char == '`' { '`' } else { ')' });
                text.push_str(&self.source[from..self.index]);
                word_start = false;
                continue;
            }
            if quote == Quote::Double {
                if char == '"' {
                    quote = Quote::None;
                }
                text.push(char);
                continue;
            }
            if matches!(char, '\'' | '"') {
                quote = if char == '"' {
                    Quote::Double
                } else {
                    Quote::Single
                };
                text.push(char);
                word_start = false;
                continue;
            }
            if closer == '`' {
                if char == '`' {
                    return text;
                }
                text.push(char);
                continue;
            }
            // `$$` is one parameter, so a quote after it is an ordinary one.
            if char == '$' && matches!(next, '\'' | '$') {
                if next == '\'' {
                    quote = Quote::Ansi;
                }
                text.push(char);
                text.push(next);
                self.index += 1;
                word_start = false;
                continue;
            }
            // A comment may hold `)` and quotes that close nothing.
            if char == '#' && word_start && parameters == 0 {
                self.skip_comment();
                continue;
            }
            if char == '$' && next == '{' {
                parameters += 1;
            } else if char == '}' && parameters > 0 {
                parameters -= 1;
            } else if parameters == 0 && char == opener {
                depth += 1;
            } else if parameters == 0 && char == closer {
                depth -= 1;
                if depth == 0 {
                    // The `)` may have closed only the pattern of a `case`, and commands follow it.
                    if has_case {
                        self.nested.push(self.source[self.index..].to_owned());
                    }
                    return text;
                }
            }
            // `case x in a)` closes nothing either; finding its `esac` is not worth the guess.
            if word_start && self.source[from..].starts_with("case") && ends_word(self.peek(3)) {
                self.complete = false;
                has_case = true;
            }
            word_start = ends_word(char);
            text.push(char);
        }
        self.complete = false;
        text
    }

    pub fn skip_comment(&mut self) {
        let rest = &self.source[self.index..];
        self.index += rest.find('\n').unwrap_or(rest.len());
    }

    /// Finds the commands in a text that bash reads as if it were double quoted: a single quote
    /// protects nothing, a backslash does.
    pub fn scan_quoted(&mut self, body: &str) {
        if self.depth == MAX_DEPTH {
            self.complete = false;
            return;
        }
        let mut inner = Lexer {
            depth: self.depth + 1,
            ..Lexer::new(body)
        };
        let mut unused = ShellWord::default();
        while let Some(char) = inner.bump() {
            match char {
                '\\' => drop(inner.bump()),
                '$' => {
                    inner.index -= 1;
                    inner.read_dollar(&mut unused);
                }
                '`' => inner.read_backticks(&mut unused),
                _ => {}
            }
        }
        self.nested.append(&mut inner.nested);
        self.complete &= inner.complete;
    }

    /// Bash evaluates a name or an expansion again, and `x[$(cmd)]` in its value runs, so only an
    /// arithmetic of plain numbers is certain.
    fn read_arithmetic(&mut self, body: &str) {
        if body.contains(|char| is_name_start(char) || matches!(char, '$' | '`')) {
            self.complete = false;
        }
        self.scan_quoted(body);
    }

    /// Reads a command between backticks; the first one is already behind.
    pub fn read_backticks(&mut self, word: &mut ShellWord) {
        let command = self.read_substitution('`');
        self.nested.push(command);
        word.value.push_str("`...`");
        word.expands = true;
    }

    pub fn read_dollar(&mut self, word: &mut ShellWord) {
        word.expands = true;
        let next = self.peek(1);
        if next == '(' && self.peek(2) == '(' {
            let start = self.index;
            self.index += 3;
            let body = self.read_substitution(')');
            // Arithmetic only when both closing parentheses touch; otherwise bash runs `$( (...) )`.
            if self.peek(0) == ')' {
                self.index += 1;
                word.value.push_str(&format!("$(({body}))"));
                self.read_arithmetic(&body);
                return;
            }
            self.index = start;
        }
        if next == '(' {
            self.index += 2;
            let command = self.read_substitution(')');
            self.nested.push(command);
            word.value.push_str("$(...)");
            return;
        }
        if next == '$' {
            self.index += 2;
            word.value.push_str("$$");
            return;
        }
        if next == '{' {
            // Bash 5.3 runs `${ cmd; }` and `${| cmd; }`.
            let first = self.peek(2);
            if is_blank(first) || matches!(first, '\n' | '|') {
                self.index += 3;
                let command = self.read_substitution('}');
                self.nested.push(command);
                self.complete = false;
                word.value.push_str("${...}");
                return;
            }
            self.complete &= is_plain_parameter(&self.source[self.index + 2..]);
        }
        // `$[...]` is the old arithmetic form.
        self.complete &= next != '[';
        self.index += 1;
        word.value.push('$');
    }
}
