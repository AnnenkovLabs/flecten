//! Markdown for model context in which paths, labels and source text cannot create markup.

use crate::truncate::truncate_middle;

/// A backtick run longer than every run inside `text`.
fn delimiter(text: &str, minimum: usize) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(minimum.max(longest + 1))
}

/// An inline code span on one line.
pub fn markdown_value(value: &str) -> String {
    let text = value.replace(['\r', '\n'], " ");
    let fence = delimiter(&text, 1);
    let padding = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{padding}{text}{padding}{fence}")
}

/// A fenced code block that its contents cannot close; `text` is the usual language.
pub fn markdown_code(text: &str, language: &str) -> String {
    let fence = delimiter(text, 3);
    format!("{fence}{language}\n{text}\n{fence}")
}

/// A heading, a list of the present fields and the text in a `text` block.
pub fn markdown_data(title: &str, fields: &[(&str, Option<String>)], text: &str) -> String {
    let mut out = format!("## {title}\n\n");
    for (name, value) in fields {
        if let Some(value) = value {
            out.push_str(&format!("- {name}: {}\n", markdown_value(value)));
        }
    }
    out.push('\n');
    out.push_str(&markdown_code(text, "text"));
    out
}

/// [`markdown_data`] with the text clipped to fit `max_bytes`; empty when even the frame does not.
pub fn markdown_excerpt(
    title: &str,
    fields: &[(&str, Option<String>)],
    text: &str,
    max_bytes: usize,
) -> String {
    let render = |room| markdown_data(title, fields, &truncate_middle(text, room).text);
    let mut room = max_bytes;
    let mut rendered = render(room);
    while room > 0 && rendered.len() > max_bytes {
        room = room.saturating_sub(rendered.len() - max_bytes);
        rendered = render(room);
    }
    if rendered.len() <= max_bytes {
        rendered
    } else {
        String::new()
    }
}
