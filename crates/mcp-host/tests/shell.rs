//! A small stand-in for the shell lexer: quotes, assignments, and no operators.

use fl_mcp_host::setup::{CommandLine, ShellReader};

pub struct Words;

impl ShellReader for Words {
    fn command_line(&self, text: &str) -> Option<CommandLine> {
        let mut words = Vec::new();
        let (mut word, mut quote, mut open) = (String::new(), None, false);
        for char in text.chars() {
            match (quote, char) {
                (Some(end), c) if c == end => quote = None,
                (Some(_), c) => word.push(c),
                (None, '\'' | '"') => (quote, open) = (Some(char), true),
                (None, ' ' | '\n') => {
                    if open {
                        words.push(std::mem::take(&mut word));
                        open = false;
                    }
                }
                (None, '|' | ';' | '<' | '>' | '&') if !open => return None,
                (None, c) => {
                    word.push(c);
                    open = true;
                }
            }
        }
        if quote.is_some() {
            return None;
        }
        if open {
            words.push(word);
        }
        let first = words
            .iter()
            .position(|word| !self.is_assignment(word))
            .unwrap_or(words.len());
        let rest = words.split_off(first);
        Some(CommandLine {
            assignments: words,
            words: rest,
            redirected: false,
        })
    }

    fn is_assignment(&self, word: &str) -> bool {
        word.split_once('=').is_some_and(|(name, _)| {
            !name.is_empty()
                && !name.starts_with(|c: char| c.is_ascii_digit())
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
    }
}
