use std::borrow::Cow;

/// `text` without the control sequences of a terminal: colors, cursor moves, titles and links. A
/// sequence that does not end takes the rest of the text with it.
pub fn strip_ansi(text: &str) -> Cow<'_, str> {
    if !text.contains(is_start) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(AnsiStripper::default().push(text))
}

/// `strip_ansi` for text that arrives in pieces: a sequence may be split between two of them.
#[derive(Default)]
pub struct AnsiStripper(State);

impl AnsiStripper {
    /// The plain text of the next piece.
    pub fn push(&mut self, text: &str) -> String {
        let mut plain = String::with_capacity(text.len());
        for char in text.chars() {
            self.0 = match step(self.0, char) {
                Some(next) => next,
                None => {
                    plain.push(char);
                    State::Text
                }
            };
        }
        plain
    }
}

#[derive(Clone, Copy, Default)]
enum State {
    #[default]
    Text,
    Escape,
    /// Before the last character of an escape such as the choice of a character set.
    Last,
    Control,
    Command,
    /// Text for the terminal that a bell does not end.
    Data,
}

/// The state after a character that belongs to a sequence, or nothing for one that is text.
fn step(state: State, char: char) -> Option<State> {
    use State::{Command, Control, Data, Escape, Last, Text};
    match (state, char) {
        (_, '\x1b') => Some(Escape),
        (Text | Escape, '\u{9b}') | (Escape, '[') => Some(Control),
        (Text | Escape, '\u{9d}') | (Escape, ']') => Some(Command),
        (Text | Escape, '\u{90}' | '\u{98}' | '\u{9e}' | '\u{9f}')
        | (Escape, 'P' | 'X' | '^' | '_') => Some(Data),
        (Text, _) => None,
        (Last, _) | (_, '\x18' | '\x1a' | '\u{9c}') | (Command, '\x07') => Some(Text),
        (Escape, ' '..='/') => Some(Last),
        (Escape, '0'..='~') | (Control, '@'..='~') => Some(Text),
        (Escape, _) => None,
        (Control | Command | Data, _) => Some(state),
    }
}

/// Escape and the single characters that stand for escape and a letter.
fn is_start(char: char) -> bool {
    matches!(
        char,
        '\x1b' | '\u{90}' | '\u{98}' | '\u{9b}' | '\u{9d}' | '\u{9e}' | '\u{9f}'
    )
}

#[cfg(test)]
mod tests {
    use super::{AnsiStripper, strip_ansi};

    #[test]
    fn leaves_only_the_text() {
        for (text, plain) in [
            ("plain", "plain"),
            ("\x1b[1;31mred\x1b[0m!", "red!"),
            ("\x1b]8;;https://a.b\x1b\\link\x1b]8;;\x07", "link"),
            ("a\x1bPq\x07x\x1b\\b\x1b(Bc\x1b7d", "abcd"),
            ("a\u{9b}2Kb\u{9d}t\u{9c}c", "abc"),
            ("a\x1b[12", "a"),
            ("a\x1b]title", "a"),
            ("a\x1b", "a"),
            // Control characters can cut a sequence short.
            ("a\x1b[1\x18b\x1bP\x1ac", "abc"),
            ("a\x1b\x07b\x1b\x1b[mc\x1b\u{e9}", "a\x07bc\u{e9}"),
        ] {
            assert_eq!(strip_ansi(text), plain, "{text:?}");
        }
    }

    #[test]
    fn a_sequence_may_be_split() {
        let mut stripper = AnsiStripper::default();
        let plain: String = ["a\x1b", "[3", "1mb\x1b]0;ti", "tle\x07c"]
            .iter()
            .map(|piece| stripper.push(piece))
            .collect();
        assert_eq!(plain, "abc");
    }
}
