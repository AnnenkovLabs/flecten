//! YAML as the files of Atlas and the skills of Lines hold it, byte for byte the same between
//! rewrites.

use fl_base::json::js_number;
use serde_json::Value;

const KEYWORDS: [&str; 30] = [
    "true", "True", "TRUE", "false", "False", "FALSE", "yes", "Yes", "YES", "no", "No", "NO", "on",
    "On", "ON", "off", "Off", "OFF", "y", "Y", "n", "N", "null", "Null", "NULL", "~", ".inf",
    ".Inf", ".INF", ".nan",
];
const SPECIAL: [&str; 6] = [".NaN", ".NAN", "+.inf", "+.Inf", "+.INF", "..."];

fn numeric(text: &str) -> bool {
    if let Some(rest) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0o")) {
        return !rest.is_empty()
            && rest
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == '+' || c == '-');
    }
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_digit() || matches!(first, '+' | '-' | '.')) || text == "+" {
        return false;
    }
    let (mut dot, mut exponent, mut sign) = (first == '.', false, false);
    chars.all(|c| match c {
        '.' => !std::mem::replace(&mut dot, true),
        'e' | 'E' => !std::mem::replace(&mut exponent, true),
        '+' | '-' => !std::mem::replace(&mut sign, true),
        c => c.is_ascii_digit(),
    })
}

fn needs_quotes(text: &str) -> bool {
    let Some(first) = text.chars().next() else {
        return true;
    };
    let blank = |c: Option<char>| c.is_none_or(|c| matches!(c, ' ' | '\t' | '\n' | '\r'));
    " \t\n\r\u{a0}&*?|-<>!%@#:".contains(first)
        || text.ends_with([' ', '\t', '\n', '\r', ':', '\u{a0}'])
        || text.contains(['"', '#', '\'', ',', '[', ']', '`', '{', '}'])
        || text
            .chars()
            .any(|c| c < ' ' || matches!(c, '\u{7f}' | '\u{85}' | '\u{2028}' | '\u{2029}'))
        || text
            .match_indices(':')
            .any(|(at, _)| blank(text[at + 1..].chars().next()))
        || text
            .match_indices("---")
            .any(|(at, _)| blank(text[at + 3..].chars().next()))
        || KEYWORDS.contains(&text)
        || SPECIAL.contains(&text)
        || numeric(text)
}

fn string(text: &str) -> String {
    if !needs_quotes(text) {
        return text.to_owned();
    }
    let mut out = String::from("\"");
    for c in text.chars() {
        let escape = match c {
            '"' => "\\\"",
            '\\' => "\\\\",
            '\0' => "\\0",
            '\u{7}' => "\\a",
            '\u{8}' => "\\b",
            '\t' => "\\t",
            '\n' => "\\n",
            '\u{b}' => "\\v",
            '\u{c}' => "\\f",
            '\r' => "\\r",
            '\u{1b}' => "\\e",
            '\u{85}' => "\\N",
            '\u{a0}' => "\\_",
            '\u{2028}' => "\\L",
            '\u{2029}' => "\\P",
            c if c < ' ' || c == '\u{7f}' => {
                out.push_str(&format!("\\x{:02x}", u32::from(c)));
                continue;
            }
            c => {
                out.push(c);
                continue;
            }
        };
        out.push_str(escape);
    }
    out.push('"');
    out
}

fn scalar(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => match (number.as_i64(), number.as_u64()) {
            (Some(whole), _) => whole.to_string(),
            (None, Some(whole)) => whole.to_string(),
            (None, None) => js_number(number.as_f64().unwrap_or_default()),
        },
        Value::String(text) => string(text),
        Value::Array(_) => "[]".into(),
        Value::Object(_) => "{}".into(),
    }
}

/// One line: `[a,b]` and `{k: v,l: w}`.
pub fn flow(value: &Value) -> String {
    match value {
        Value::Array(items) => {
            let items: Vec<_> = items.iter().map(flow).collect();
            format!("[{}]", items.join(","))
        }
        Value::Object(map) => {
            let entries: Vec<_> = map
                .iter()
                .map(|(key, value)| format!("{}: {}", string(key), flow(value)))
                .collect();
            format!("{{{}}}", entries.join(","))
        }
        value => scalar(value),
    }
}

/// Indented block style, without a final newline.
pub fn block(value: &Value) -> String {
    nested(value, 0)
}

fn nested(value: &Value, indent: usize) -> String {
    let between = format!("\n{}", " ".repeat(indent));
    match value {
        Value::Object(map) if !map.is_empty() => {
            let entries: Vec<_> = map
                .iter()
                .map(|(key, value)| match value {
                    Value::Object(_) | Value::Array(_) => format!(
                        "{}: \n{}{}",
                        string(key),
                        " ".repeat(indent + 2),
                        nested(value, indent + 2)
                    ),
                    value => format!("{}: {}", string(key), scalar(value)),
                })
                .collect();
            entries.join(&between)
        }
        Value::Array(items) if !items.is_empty() => {
            let items: Vec<_> = items
                .iter()
                .map(|item| format!("- {}", nested(item, indent + 2)))
                .collect();
            items.join(&between)
        }
        value => scalar(value),
    }
}
