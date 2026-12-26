//! The text of a page for `browser_read` and for opening in browse mode.

use std::collections::BTreeSet;

use fl_base::utf16;

use crate::reply::{BrowserReply, FrameText};

/// Characters of one part of a long page.
pub(crate) const PART: usize = 12_000;

fn whole_text(texts: &[FrameText]) -> String {
    let parts = texts.iter().enumerate().map(|(index, frame)| {
        if index > 0 {
            format!("### Frame: {}\n\n{}", frame.url, frame.text)
        } else {
            frame.text.clone()
        }
    });
    parts.collect::<Vec<_>>().join("\n\n")
}

/// The lines that hold the words with a line around them, under the heading they stand in.
fn matching(text: &str, find: &str) -> String {
    let wanted = find.to_lowercase();
    let lines = text.split('\n');
    let lines: Vec<&str> = lines
        .filter(|line| !fl_base::strings::trim(line).is_empty())
        .collect();
    let is_heading = |line: &str| line.starts_with('#');
    let mut keep = BTreeSet::new();
    let mut heading = None;
    for (index, line) in lines.iter().enumerate() {
        if is_heading(line) {
            heading = Some(index);
        }
        if !line.to_lowercase().contains(&wanted) {
            continue;
        }
        keep.extend(heading);
        keep.extend(index.checked_sub(1));
        keep.insert(index);
        if lines.get(index + 1).is_some_and(|next| !is_heading(next)) {
            keep.insert(index + 1);
        }
    }
    let mut shown = Vec::new();
    let mut last = None;
    for at in keep {
        let gap = last.is_some_and(|last: usize| last + 1 != at);
        shown.push(format!("{}{}", if gap { "\n" } else { "" }, lines[at]));
        last = Some(at);
    }
    shown.join("\n")
}

/// The part of the page from character `from`, at most `part` characters long, or with `find` only
/// the passages that hold it.
pub(crate) fn page_text(
    reply: &BrowserReply,
    find: Option<&str>,
    from: usize,
    part: usize,
) -> String {
    let texts = reply.texts.as_deref().unwrap_or_default();
    let mut text = whole_text(texts);
    if text.is_empty() {
        return "The page has no text yet. browser_look shows its controls.".into();
    }
    if let Some(find) = find {
        text = matching(&text, find);
        if text.is_empty() {
            return format!(
                "No text on the page matches \"{find}\". Try another word or call browser_read without find."
            );
        }
    }
    let shown = utf16::slice(&text, from, from.saturating_add(part));
    let (end, length) = (from + utf16::len(shown), utf16::len(&text));
    let mut parts = vec![if shown.is_empty() {
        "Nothing from there on.".to_owned()
    } else {
        shown.to_owned()
    }];
    if end < length {
        let left = length - end;
        parts.push(format!(
            "{left} more characters. Call browser_read with from: {end}."
        ));
    }
    if from == 0 && texts.first().is_some_and(|main| main.partial) {
        parts.push("This is the main part of the page. `find` also searches around it.".to_owned());
    }
    parts.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(text: &str, partial: bool) -> BrowserReply {
        let frame = |url: &str, text: &str| FrameText {
            url: url.into(),
            text: text.into(),
            partial,
        };
        BrowserReply {
            texts: Some(vec![frame("a", text), frame("b", "inside")]),
            ..BrowserReply::default()
        }
    }

    #[test]
    fn a_page_comes_in_parts_and_says_where_the_next_one_starts() {
        let page = page("one two", true);
        assert_eq!(
            page_text(&page, None, 0, 7),
            "one two\n\n22 more characters. Call browser_read with from: 7.\n\nThis is the main part of the page. `find` also searches around it."
        );
        assert_eq!(page_text(&page, None, 7, 99), "\n\n### Frame: b\n\ninside");
        assert_eq!(page_text(&page, None, 40, 99), "Nothing from there on.");
    }

    #[test]
    fn found_lines_keep_their_heading_and_their_neighbours() {
        let page = page(
            "# Top\nx\n\n## Prices\na\nb\nc 5 EUR\nd\ne\n## Other\nz",
            false,
        );
        assert_eq!(
            page_text(&page, Some("eur"), 0, PART),
            "## Prices\n\nb\nc 5 EUR\nd"
        );
        assert!(page_text(&page, Some("q"), 0, PART).starts_with("No text on the page matches"));
    }
}
