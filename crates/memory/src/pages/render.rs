//! The Markdown of a page and of the message that replaces compacted turns.

use std::path::PathBuf;

use fl_events::context_summary::SummaryFields;

use super::summary::PageField;

/// How every such message starts.
pub const PAGE_HEADER: &str = "Context summary from earlier work";

/// Where the full text of a page and the tool outputs are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pointers {
    pub path: Option<PathBuf>,
    pub logs_dir: Option<PathBuf>,
}

/// What a page message is made of.
#[derive(Debug, Clone)]
pub struct PageRender<'a> {
    pub page: u64,
    pub summary: &'a SummaryFields,
    pub request: Option<&'a str>,
    pub pointers: Pointers,
}

/// The page as it is saved to disk.
pub fn render_page(page: u64, summary: &SummaryFields, request: Option<&str>) -> String {
    let mut lines = vec![format!("# Page {page}"), String::new()];
    for field in PageField::ALL {
        lines.push(format!("## {}\n{}", field.title(), field.of(summary)));
        lines.push(String::new());
    }
    if let Some(request) = request.filter(|request| !request.is_empty()) {
        lines.push("## Original request (verbatim)".to_owned());
        lines.push(request.to_owned());
    }
    fl_base::strings::trim(&lines.join("\n")).to_owned()
}

/// The user message that replaces compacted turns. It points to the full pages on disk.
pub fn page_context_message(input: &PageRender<'_>) -> String {
    let mut disk = Vec::new();
    if let Some(path) = &input.pointers.path {
        disk.push(format!("Full page on disk: {}", path.display()));
    }
    if let Some(logs) = &input.pointers.logs_dir {
        disk.push(format!("Full tool outputs: {}", logs.display()));
    }
    if input.pointers.path.is_some() {
        disk.push("When the context tool is available, use context list to find earlier pages, context read with page, kind and offset/limit to inspect a line range, or context search with query to find exact text in archived summaries and transcripts. Otherwise read the page files directly with the available file tools.".to_owned());
    }
    disk.push(fl_base::prompt!("page-continuation.md", trim).into_owned());
    format!(
        "{PAGE_HEADER} (older turns were compacted into page {}):\n\n{}\n\n{}",
        input.page,
        render_page(input.page, input.summary, input.request),
        disk.join("\n")
    )
}
