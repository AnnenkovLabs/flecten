//! The new diagnostics of a change, as a tool result tells them to the model.

use std::path::Path;

use fl_base::paths::display_path;

use crate::DiagnosticItem;

const MAX_ITEMS_PER_FILE: usize = 8;
const MAX_TOTAL_ITEMS: usize = 12;

/// Messages grouped by file in the order they came; empty for none.
pub fn format_diagnostic_delta(cwd: &Path, items: &[DiagnosticItem]) -> String {
    let mut grouped: Vec<(String, Vec<&DiagnosticItem>)> = Vec::new();
    for item in items {
        let display = display_path(cwd, Path::new(&item.file));
        match grouped.iter_mut().find(|(name, _)| *name == display) {
            Some((_, list)) => list.push(item),
            None => grouped.push((display, vec![item])),
        }
    }
    let mut sections = Vec::new();
    let (mut emitted, mut omitted) = (0, 0);
    for (display, list) in grouped {
        let allowed = MAX_ITEMS_PER_FILE.min(MAX_TOTAL_ITEMS - emitted);
        if allowed == 0 {
            omitted += list.len();
            continue;
        }
        let shown = list.len().min(allowed);
        emitted += shown;
        let mut lines = vec![format!("New diagnostics in {display} ({}):", list.len())];
        for item in &list[..shown] {
            let tag = item
                .code
                .as_ref()
                .or(item.source.as_ref())
                .filter(|tag| !tag.is_empty())
                .map_or_else(String::new, |tag| format!(" [{tag}]"));
            lines.push(format!(
                "- line {}:{}{tag}: {}",
                item.line, item.column, item.message
            ));
        }
        if list.len() > shown {
            lines.push(format!(
                "- ... and {} more in {display}",
                list.len() - shown
            ));
        }
        sections.push(lines.join("\n"));
    }
    if omitted > 0 {
        sections.push(format!(
            "... and {omitted} more new diagnostic(s) in other files."
        ));
    }
    sections.join("\n\n")
}
