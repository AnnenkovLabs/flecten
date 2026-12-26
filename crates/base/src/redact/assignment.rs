use super::mask::is_sensitive_name;

pub(super) struct Assignment {
    /// Where the value starts.
    pub value: usize,
    pub quote: Option<char>,
    pub is_closed: bool,
}

/// The first `:` or `=` of a word that stands behind the name of a credential.
pub(super) fn assignment(token: &str) -> Option<Assignment> {
    let mut name = String::new();
    for (index, byte) in token.bytes().enumerate() {
        if matches!(byte, b':' | b'=') && is_sensitive_name(&name) {
            let value = &token[index + 1..];
            let quote = value
                .chars()
                .next()
                .filter(|char| matches!(char, '"' | '\''));
            let is_closed = quote.is_some_and(|quote| value[1..].contains(quote));
            return Some(Assignment {
                value: index + 1,
                quote,
                is_closed,
            });
        }
        if byte.is_ascii_alphanumeric() {
            name.push(char::from(byte.to_ascii_lowercase()));
        }
    }
    None
}

pub(super) fn is_bearer(token: &str) -> bool {
    let name = token
        .bytes()
        .filter(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(byte));
    name.map(|byte| byte.to_ascii_lowercase()).eq(*b"bearer")
}
