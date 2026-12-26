//! Markdown around data: nothing inside a value or a block can end it.

use crate::truncate::truncate_middle;

/// A name with its value; a field without a value is left out.
pub type Field<'a> = (&'a str, Option<String>);

/// Backticks longer than every run of them in `text`.
fn fence(text: &str, minimum: usize) -> String {
    let longest = text
        .split(|char| char != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    "`".repeat(minimum.max(longest + 1))
}

/// `value` as an inline code span on one line, so paths and remote labels cannot create Markdown.
pub fn markdown_value(value: &str) -> String {
    let text = value.replace(['\r', '\n'], " ");
    let fence = fence(&text, 1);
    let padding = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{padding}{text}{padding}{fence}")
}

/// `text` byte for byte in a fenced code block. The usual `language` is `text`.
pub fn markdown_code(text: &str, language: &str) -> String {
    let fence = fence(text, 3);
    format!("{fence}{language}\n{text}\n{fence}")
}

/// A heading, a list of fields and a code block.
pub fn markdown_data(title: &str, fields: &[Field<'_>], text: &str) -> String {
    let mut lines = vec![format!("## {title}"), String::new()];
    lines.extend(fields.iter().filter_map(|(name, value)| {
        value
            .as_ref()
            .map(|value| format!("- {name}: {}", markdown_value(value)))
    }));
    lines.push(String::new());
    lines.push(markdown_code(text, "text"));
    lines.join("\n")
}

/// `markdown_data` whose text is cut so the whole fits into `max` bytes; empty when nothing fits.
pub fn markdown_excerpt(title: &str, fields: &[Field<'_>], text: &str, max: usize) -> String {
    let mut room = max;
    loop {
        let rendered = markdown_data(title, fields, &truncate_middle(text, room).text);
        if rendered.len() <= max {
            return rendered;
        }
        if room == 0 {
            return String::new();
        }
        room = room.saturating_sub(rendered.len() - max);
    }
}
