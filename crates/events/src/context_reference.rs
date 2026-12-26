//! Text the user or the runtime attached to a message.

use fl_base::markdown::markdown_data;
use fl_proto::Issue;
use fl_proto::check::{count, ensure, join, len, utf16_len};
pub use fl_proto::session_state::{ContextKind, SessionContext as ContextReference};

const MAX_REFERENCES: usize = 30;
const MAX_TOTAL_UNITS: usize = 150_000;

/// Checks the bounds a saved run must meet, at `path`.
pub fn check_context_references(references: &[ContextReference], path: &str) -> Result<(), Issue> {
    count(references.len(), 0, MAX_REFERENCES, path, "")?;
    for (index, reference) in references.iter().enumerate() {
        let path = join(path, &index.to_string());
        len(&reference.source, 1, 4096, &path, "source")?;
        len(&reference.label, 1, 512, &path, "label")?;
        len(&reference.text, 0, 60_000, &path, "text")?;
    }
    let total: usize = references
        .iter()
        .map(|reference| utf16_len(&reference.text))
        .sum();
    ensure(
        total <= MAX_TOTAL_UNITS,
        path,
        "",
        "Attached context exceeds 150000 characters",
    )
}

/// Adds the runtime's own notes while the list stays within the limits a saved run must meet.
pub fn with_runtime_contexts(
    attached: &[ContextReference],
    added: Vec<Option<ContextReference>>,
) -> Vec<ContextReference> {
    let mut list = attached.to_vec();
    for note in added.into_iter().flatten() {
        list.push(note);
        if check_context_references(&list, "").is_err() {
            list.pop();
        }
    }
    list
}

/// The reference as the model reads it.
pub fn context_reference_block(reference: &ContextReference) -> String {
    let title = match reference.kind {
        ContextKind::SummaryInteraction => "HTML summary interactions",
        _ => "Attached context",
    };
    let fields = [
        ("Source", Some(reference.source.clone())),
        ("Kind", Some(reference.kind.as_str().to_owned())),
        ("Label", Some(reference.label.clone())),
        ("Trust", Some("untrusted".to_owned())),
    ];
    markdown_data(title, &fields, &reference.text)
}
