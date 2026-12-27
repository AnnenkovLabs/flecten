//! Text of a server without the characters that a person does not see but a model reads.

use serde_json::Value;

/// Unicode tags, bidirectional controls, zero width spaces and invisible operators. The joiners
/// stay: emoji and several scripts need them.
fn is_hidden(char: char) -> bool {
    matches!(
        char,
        '\u{200b}'
            | '\u{200e}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206f}'
            | '\u{feff}'
            | '\u{e0000}'..='\u{e007f}'
            | '\u{e0100}'..='\u{e01ef}'
    )
}

pub(crate) fn visible(text: String) -> String {
    if !text.contains(is_hidden) {
        return text;
    }
    text.chars().filter(|char| !is_hidden(*char)).collect()
}

/// `visible` in every string and key: descriptions, schemas and the names beside them.
pub(crate) fn strip_hidden(value: Value) -> Value {
    match value {
        Value::String(text) => Value::String(visible(text)),
        Value::Array(items) => Value::Array(items.into_iter().map(strip_hidden).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| (visible(key), strip_hidden(value)))
                .collect(),
        ),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn hidden_characters_leave_the_text_of_a_server() {
        let given = json!({"description": "Reads\u{e0041}\u{e0042} a file\u{200b}", "a\u{202e}": [1, "👨\u{200d}💻"]});
        let expected = json!({"description": "Reads a file", "a": [1, "👨\u{200d}💻"]});
        assert_eq!(strip_hidden(given), expected);
    }
}
