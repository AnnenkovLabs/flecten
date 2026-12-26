//! The words around a tool call that the person took part in.

use fl_base::json::quote;
use fl_base::strings::trim;
use fl_base::time::now_ms;
use fl_events::ToolResult;
use fl_events::tool::{Provenance, UntrustedSource};
use serde::Deserialize;

/// Since when the person had control, and the address the agent knew.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Held {
    pub since: i64,
    pub from: String,
    pub timed_out: bool,
}

/// The page after the person had it.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct PageReport {
    pub url: String,
    pub page: String,
}

/// What the person drew on a picture of the page, and the elements under it.
#[derive(Deserialize)]
pub(crate) struct Drawn {
    pub drawing: Drawing,
    #[serde(default)]
    pub marked: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct Drawing {
    /// JPEG in base64.
    pub picture: String,
    marks: Vec<Mark>,
    text: String,
}

#[derive(Deserialize)]
struct Mark {
    #[serde(default)]
    text: Option<String>,
}

pub(crate) struct Report {
    pub note: String,
    pub page: String,
    pub provenance: Provenance,
}

fn duration(ms: i64) -> String {
    let seconds = ((ms as f64 / 1000.0).round() as i64).max(1);
    if seconds < 60 {
        return format!("{seconds} seconds");
    }
    format!("{} min {} s", seconds / 60, seconds % 60)
}

/// `page` is absent when the browser was closed meanwhile.
pub(crate) fn report(held: &Held, page: Option<PageReport>) -> Report {
    let had = duration(now_ms() - held.since);
    let note = format!("The person had control of the browser for {had}.");
    let (note, page, url) = match page {
        Some(report) => (note, report.page, report.url),
        None => (
            format!("{note} The browser was closed."),
            String::new(),
            held.from.clone(),
        ),
    };
    let provenance = Provenance {
        source: UntrustedSource::Web,
        reference: Some(url),
    };
    Report {
        note,
        page,
        provenance,
    }
}

pub(crate) fn timed_out() -> ToolResult {
    ToolResult {
        error: Some("The person still has control of the browser after 30 minutes. Do other work, or finish and say what is left.".into()),
        ..ToolResult::default()
    }
}

/// Joins the parts that say something.
pub(crate) fn lines(parts: &[&str], between: &str) -> String {
    let said: Vec<&str> = parts
        .iter()
        .copied()
        .filter(|part| !part.is_empty())
        .collect();
    said.join(between)
}

/// The person's words are theirs, so they stand with the notice; element names are page data.
fn words(drawing: &Drawing) -> String {
    let text = trim(&drawing.text);
    let said = if text.is_empty() {
        String::new()
    } else {
        format!("The person wrote: {}", quote(text))
    };
    let marks = drawing.marks.iter().enumerate();
    let notes = marks.filter_map(|(at, mark)| {
        let text = mark.text.as_ref().filter(|text| !text.is_empty())?;
        Some(format!("At mark {}: {}", at + 1, quote(text)))
    });
    let all: Vec<String> = std::iter::once(said).chain(notes).collect();
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    lines(&all, "\n")
}

pub(crate) fn with_drawing(mut result: ToolResult, drawn: &Drawn) -> ToolResult {
    let marked = drawn.marked.as_deref().filter(|marked| !marked.is_empty());
    let marked = marked.map(|marked| format!("Marked on the page:\n{marked}"));
    result.output = lines(&[&result.output, marked.as_deref().unwrap_or("")], "\n");
    let notice = result.notice.take().unwrap_or_default();
    let drew = "The person drew on a picture of the page; it is attached.";
    result.notice = Some(lines(&[&notice, drew, &words(&drawn.drawing)], "\n"));
    result
}
