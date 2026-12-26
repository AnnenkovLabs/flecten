//! A plan as Markdown: its title, its headings and edits of one section.

use fl_base::strings::trim;
use markdown::mdast::Node;
use markdown::{ParseOptions, to_mdast};

struct Heading {
    depth: u8,
    text: String,
    start: usize,
    end: usize,
}

/// Headings at the top level of the document; one inside a list or a quote opens no section.
fn headings(source: &str) -> Vec<Heading> {
    // Without MDX no input is a syntax error.
    let Ok(Node::Root(root)) = to_mdast(source, &ParseOptions::gfm()) else {
        return Vec::new();
    };
    root.children
        .iter()
        .filter_map(|node| {
            let Node::Heading(heading) = node else {
                return None;
            };
            let position = heading.position.as_ref()?;
            Some(Heading {
                depth: heading.depth,
                text: trim(&node.to_string()).to_owned(),
                start: position.start.offset,
                end: position.end.offset,
            })
        })
        .collect()
}

pub(super) struct Titled {
    pub(super) title: Option<String>,
    pub(super) body: String,
}

/// A leading level 1 heading is the title of the plan.
pub(super) fn split_title(markdown: &str) -> Titled {
    let source = trim(markdown);
    match headings(source).into_iter().next() {
        Some(first) if first.depth == 1 && first.start == 0 => Titled {
            title: Some(first.text).filter(|title| !title.is_empty()),
            body: trim(source.get(first.end..).unwrap_or_default()).to_owned(),
        },
        _ => Titled {
            title: None,
            body: source.to_owned(),
        },
    }
}

pub(super) fn join_title(title: Option<&str>, body: &str) -> String {
    match title {
        Some(title) => format!("# {title}\n\n{body}")
            .trim_end_matches(fl_base::strings::is_space)
            .to_owned(),
        None => body.to_owned(),
    }
}

/// Replaces the section under the heading `section` up to the next heading of the same or a
/// higher level, adds it at the end when there is none, and removes it when `text` is empty.
pub(super) fn edit_section(body: &str, section: &str, text: &str) -> String {
    // "## Steps" and "Steps" name the same section.
    let name = headings(trim(section))
        .into_iter()
        .next()
        .map_or_else(|| trim(section).to_owned(), |heading| heading.text);
    let all = headings(body);
    let index = all.iter().position(|heading| heading.text == name);
    let found = index.and_then(|index| all.get(index));
    let start = found.map_or(body.len(), |found| found.start);
    let end = match (index, found) {
        (Some(index), Some(found)) => all
            .iter()
            .skip(index + 1)
            .find(|heading| heading.depth <= found.depth)
            .map_or(body.len(), |heading| heading.start),
        _ => body.len(),
    };
    let depth = found.map_or_else(
        || all.iter().map(|heading| heading.depth).fold(2, u8::min),
        |found| found.depth,
    );
    let mut replacement = trim(text).to_owned();
    // Text that opens with a heading of this level brings its own, which may rename the section.
    let brings_own = headings(&replacement)
        .into_iter()
        .next()
        .is_some_and(|own| own.start == 0 && (own.text == name || own.depth <= depth));
    if !replacement.is_empty() && !brings_own {
        let line = match found {
            Some(found) => body
                .get(found.start..found.end)
                .unwrap_or_default()
                .to_owned(),
            None => format!("{} {name}", "#".repeat(usize::from(depth))),
        };
        replacement = format!("{line}\n\n{replacement}");
    }
    [
        trim(body.get(..start).unwrap_or(body)),
        replacement.as_str(),
        trim(body.get(end..).unwrap_or_default()),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n")
}

/// The headings as an indented list.
pub(super) fn outline(body: &str) -> String {
    let all = headings(body);
    let top = all.iter().map(|heading| heading.depth).min().unwrap_or(1);
    let lines: Vec<_> = all
        .iter()
        .map(|heading| {
            let indent = "  ".repeat(usize::from(heading.depth - top));
            format!("{indent}- {}", heading.text)
        })
        .collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: &str =
        "## Goal\n\nShip it.\n\n## Steps\n\n1. One\n\n### Detail\n\nx\n\n## Risks\n\nNone.";

    #[test]
    fn the_leading_heading_is_the_title() {
        let split = split_title("# Ünïcode plan\n\nbody");
        assert_eq!(split.title.as_deref(), Some("Ünïcode plan"));
        assert_eq!(split.body, "body");
        assert_eq!(split_title("intro\n\n# Late").title, None);
    }

    #[test]
    fn a_section_is_replaced_added_and_removed() {
        let replaced = edit_section(PLAN, "## Steps", "1. Two");
        assert_eq!(
            replaced,
            "## Goal\n\nShip it.\n\n## Steps\n\n1. Two\n\n## Risks\n\nNone."
        );
        assert!(
            edit_section(PLAN, "Tests", "Run them.").ends_with("None.\n\n## Tests\n\nRun them.")
        );
        assert!(!edit_section(PLAN, "Risks", "").contains("Risks"));
        assert!(edit_section(PLAN, "Goal", "## Aim\n\nWin.").starts_with("## Aim\n\nWin."));
    }

    #[test]
    fn headings_in_code_and_quotes_open_no_section() {
        assert_eq!(
            outline("## A\n\n```\n## no\n```\n\n> ## quoted\n\n### B"),
            "- A\n  - B"
        );
    }
}
