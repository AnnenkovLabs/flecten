//! Which chats changed files under a folder.

use std::sync::Arc;

use fl_base::markdown::markdown_value;
use fl_base::redact::redact;
use fl_events::ToolResult;
use indexmap::{IndexMap, IndexSet};

use super::edits::Edit;
use super::history::{Lookup, OUTSIDE};

const FILE_LIMIT: usize = 30;

impl Lookup<'_> {
    pub(super) fn folder(mut self) -> ToolResult {
        let shown = self.shown();
        let mut chats: IndexMap<String, Vec<Arc<Edit>>> = IndexMap::new();
        for edit in &self.edits {
            let chat = self.chats.chat_of(edit).to_owned();
            chats.entry(chat).or_default().push(Arc::clone(edit));
        }
        if chats.is_empty() {
            return self.done(vec![format!(
                "No chat recorded a change under {shown}: whatever changed there was {OUTSIDE}."
            )]);
        }
        let mut sections = Vec::new();
        for (chat, own) in chats.iter().take(self.query.limit) {
            let files: IndexSet<String> = own.iter().map(|edit| self.file_label(edit)).collect();
            let names = files
                .iter()
                .take(FILE_LIMIT)
                .map(|file| markdown_value(&redact(file)));
            let names = names.collect::<Vec<_>>().join(", ");
            let more = match files.len().saturating_sub(FILE_LIMIT) {
                0 => String::new(),
                more => format!(" and {more} more"),
            };
            sections.push(format!(
                "- chat: {}\n  - state: {}\n  - last change: {}\n  - files: {names}{more}",
                self.who(chat),
                self.state(chat),
                own[0].checkpoint.created_at,
            ));
        }
        self.done(vec![
            format!("# Chats that changed files under {shown}"),
            sections.join("\n"),
        ])
    }

    fn file_label(&self, edit: &Edit) -> String {
        let branch = edit.branch.as_ref();
        let branch = branch.map(|name| format!(" (branch {name}, not in this checkout yet)"));
        let doubt = self
            .uncertain(edit)
            .map_or("", |_| " (attribution uncertain)");
        format!("{}{}{doubt}", edit.file.path, branch.unwrap_or_default())
    }
}
