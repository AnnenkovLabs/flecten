//! The block that tells the model what a term means.

use fl_base::markdown::markdown_data;
use fl_proto::dictionary::DictionarySource;

use super::DictionaryMatch;

/// Keeps the definition before optional detail and cuts it only when it alone is too large.
pub fn render_dictionary_match(
    found: &DictionaryMatch,
    fits: &dyn Fn(&str) -> bool,
) -> Option<String> {
    let entry = &found.entry;
    let source = match entry.source {
        Some(DictionarySource::Local) => "local",
        _ => "public",
    };
    let mut fields = vec![
        ("Term", Some(entry.term.clone())),
        ("Matched alias", Some(found.matched_alias.clone())),
        ("Category", Some(entry.category.clone())),
        ("Dictionary", Some(source.to_owned())),
        ("Identifier", Some(entry.id.clone())),
        (
            "Revision",
            entry.revision.map(|revision| revision.to_string()),
        ),
    ];
    let mut sections = vec![format!("Definition:\n{}", entry.definition)];
    if let Some(clarification) = &entry.clarification {
        sections.push(format!("Clarification:\n{clarification}"));
    }
    if !entry.sources.is_empty() {
        sections.push(format!("Sources:\n{}", entry.sources.join("\n")));
    }
    while !sections.is_empty() {
        let block = markdown_data("Term definition", &fields, &sections.join("\n\n"));
        if fits(&block) {
            return Some(block);
        }
        sections.pop();
    }

    fields.push(("Definition truncated", Some("true".to_owned())));
    let ends: Vec<usize> = entry.definition.char_indices().map(|(at, _)| at).collect();
    let (mut start, mut end) = (1, ends.len().saturating_sub(1));
    let mut excerpt = None;
    while start <= end {
        let length = (start + end) / 2;
        let text = format!("Definition:\n{}…", &entry.definition[..ends[length]]);
        let block = markdown_data("Term definition", &fields, &text);
        if fits(&block) {
            excerpt = Some(block);
            start = length + 1;
        } else {
            end = length - 1;
        }
    }
    excerpt
}
