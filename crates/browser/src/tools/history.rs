//! The pages visited in the agent browser, for the model.

use std::sync::Arc;

use fl_base::time::local_date_time;
use fl_base::{BoxFuture, Result, utf16};
use fl_browser_vault::VisitQuery;
use fl_events::ToolResult;
use fl_ports::ToolContext;
use fl_proto_services::browser::Visit;
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::Value;
use url::Url;

use super::Parts;

const LINES: usize = 30;

fn site(url: &str) -> String {
    let url = Url::parse(url).ok();
    let host = url
        .as_ref()
        .and_then(|url| Some((url.host_str()?, url.port())));
    match host {
        Some((host, Some(port))) => format!("{host}:{port}"),
        Some((host, None)) if !host.is_empty() => host.to_owned(),
        _ => "files".to_owned(),
    }
}

/// Newest first, grouped by site, each address once.
fn history_text(visits: &[Visit]) -> String {
    let mut sites: IndexMap<String, IndexMap<&str, (&Visit, usize)>> = IndexMap::new();
    for visit in visits {
        let pages = sites.entry(site(&visit.url)).or_default();
        pages.entry(&visit.url).or_insert((visit, 0)).1 += 1;
    }
    let mut lines = Vec::new();
    let mut shown = 0;
    for (name, pages) in sites {
        // A heading alone tells nothing, and the last line is kept for what was left out.
        if lines.len() + 2 >= LINES {
            break;
        }
        lines.push(name);
        for (visit, count) in pages.into_values() {
            if lines.len() + 1 >= LINES {
                break;
            }
            let times = if count > 1 {
                format!(" x{count}")
            } else {
                String::new()
            };
            let title = visit.title.replace('\n', " ");
            lines.push(format!(
                "  {} {}{times}  {}  {}",
                local_date_time(visit.at),
                visit.by.as_str(),
                utf16::head(&title, 80),
                utf16::head(&visit.url, 200)
            ));
            shown += count;
        }
    }
    if shown < visits.len() {
        let left = visits.len() - shown;
        lines.push(format!(
            "{left} more visits not shown. Narrow with find or days."
        ));
    }
    lines.join("\n")
}

#[derive(Deserialize)]
struct Args {
    find: Option<String>,
    days: Option<u32>,
}

pub(super) fn run(
    parts: Arc<Parts>,
    args: Value,
    _context: ToolContext,
) -> BoxFuture<'static, Result<ToolResult>> {
    Box::pin(async move {
        let Args { find, days } = fl_base::json::read(args)?;
        let query = VisitQuery {
            find,
            days,
            ..VisitQuery::default()
        };
        let visits = parts.service.history.list(query).await?;
        Ok(ToolResult::ok(if visits.is_empty() {
            "No visited page matches in the browser's history.".into()
        } else {
            history_text(&visits)
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fl_proto_services::browser::VisitBy;

    #[test]
    fn at_most_30_lines_are_shown_by_site_with_repeats_counted() {
        let visits: Vec<Visit> = (0..200)
            .map(|index| Visit {
                id: index.to_string(),
                at: 1_700_000_000_000,
                url: format!("https://site{}.test:8080/{}", index % 3, index % 40),
                title: "A\npage".into(),
                session_id: "s".into(),
                by: VisitBy::Agent,
            })
            .collect();
        let text = history_text(&visits);
        let lines: Vec<&str> = text.split('\n').collect();
        assert_eq!(lines.len(), LINES);
        assert_eq!(lines[0], "site0.test:8080");
        assert!(lines[1].contains(" agent x2  A page  https://site0.test:8080/0"));
        assert!(lines[29].ends_with("more visits not shown. Narrow with find or days."));
        assert_eq!(site("file:///home/x"), "files");
    }
}
