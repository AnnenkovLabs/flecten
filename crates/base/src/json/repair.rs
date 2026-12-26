use std::fmt::Write;

use serde_json::Value;

/// Raw control characters inside strings become escapes: models write line breaks as they are.
pub(super) fn escape_control_chars(text: &str) -> String {
    let mut output = String::with_capacity(text.len() + 16);
    let mut in_string = false;
    let mut chars = text.chars();
    while let Some(char) = chars.next() {
        match char {
            '"' => {
                in_string = !in_string;
                output.push(char);
            }
            '\\' if in_string => {
                output.push(char);
                output.extend(chars.next());
            }
            '\n' if in_string => output.push_str("\\n"),
            '\r' if in_string => output.push_str("\\r"),
            '\t' if in_string => output.push_str("\\t"),
            char if in_string && char < ' ' => {
                let _ = write!(output, "\\u{:04x}", char as u32);
            }
            char => output.push(char),
        }
    }
    output
}

/// Closes an object whose end is missing, in the first way that gives an object.
pub(super) fn close_truncated(text: &str) -> Option<Value> {
    const SUFFIXES: [&str; 5] = ["\"}", "\"}}", "}", "\": \"\"}", "]"];
    if !text.starts_with('{') {
        return None;
    }
    SUFFIXES
        .iter()
        .filter_map(|suffix| super::parse(&format!("{text}{suffix}")).ok())
        .find(Value::is_object)
}

/// `text` with U+FFFD for every escaped half of a surrogate pair, or nothing when it has none.
pub fn replace_lone_surrogates(text: &str) -> Option<String> {
    let mut output = String::new();
    let mut copied = 0;
    let mut index = 0;
    while let Some(found) = text[index..].find('\\') {
        let at = index + found;
        let Some(unit) = escaped_unit(text, at) else {
            // Any other escape: step over it whole, so its second character starts nothing.
            index = at + 1 + text[at + 1..].chars().next().map_or(0, char::len_utf8);
            continue;
        };
        let is_pair = (0xd800..0xdc00).contains(&unit)
            && escaped_unit(text, at + 6).is_some_and(|low| (0xdc00..0xe000).contains(&low));
        index = if is_pair { at + 12 } else { at + 6 };
        if !is_pair && (0xd800..0xe000).contains(&unit) {
            output.push_str(&text[copied..at]);
            output.push_str("\\ufffd");
            copied = index;
        }
    }
    (copied > 0).then(|| output + &text[copied..])
}

/// The unit of a `\uXXXX` escape at `at`.
fn escaped_unit(text: &str, at: usize) -> Option<u32> {
    let digits = text.get(at..at + 6)?.strip_prefix("\\u")?;
    digits
        .bytes()
        .all(|byte| byte.is_ascii_hexdigit())
        .then_some(())?;
    u32::from_str_radix(digits, 16).ok()
}
