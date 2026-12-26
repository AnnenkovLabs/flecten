//! Character classes of a shell line and the parameters that are plain values.

/// `$@`, `$?` and the other one-character parameters that are not digits or names.
const SPECIAL_PARAMETERS: &str = "@*#?-$!";
/// What may follow the name in `${name...}` without evaluating or assigning anything.
const PLAIN_OPERATORS: &str = "}-+?#%/^,";
const PLAIN_AFTER_COLON: &str = "-+?";

pub(super) fn is_name_start(char: char) -> bool {
    char.is_ascii_alphabetic() || char == '_'
}

pub(super) fn is_name_char(char: char) -> bool {
    is_name_start(char) || char.is_ascii_digit()
}

pub(super) fn is_blank(char: char) -> bool {
    matches!(char, ' ' | '\t' | '\r')
}

pub(super) fn is_operator(char: char) -> bool {
    matches!(char, ';' | '&' | '|' | '(' | ')' | '\n')
}

pub(super) fn is_redirect(char: char) -> bool {
    matches!(char, '>' | '<')
}

/// Whether an unquoted `char` ends the word before it.
pub(super) fn ends_word(char: char) -> bool {
    is_blank(char) || is_operator(char) || is_redirect(char)
}

/// `name}` and its default and pattern forms. Subscripts, offsets, `=`, `!` and `@` run code.
pub(super) fn is_plain_parameter(text: &str) -> bool {
    let text = match text.strip_prefix('#') {
        Some(rest) if !rest.starts_with('}') => rest,
        _ => text,
    };
    let name = text.trim_start_matches(is_name_char);
    let rest = if name.len() < text.len() {
        name
    } else {
        match text.strip_prefix(|char| SPECIAL_PARAMETERS.contains(char)) {
            Some(rest) => rest,
            None => return false,
        }
    };
    let is_plain = match rest.strip_prefix(':') {
        Some(after) => after.starts_with(|char| PLAIN_AFTER_COLON.contains(char)),
        None => rest.starts_with(|char| PLAIN_OPERATORS.contains(char)),
    };
    if !is_plain {
        return false;
    }
    let mut depth = 1;
    for char in rest.chars() {
        match char {
            // Quotes inside the braces follow rules of their own: do not guess.
            '\'' | '"' => return false,
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return true;
        }
    }
    false
}
