//! Reading and searching archived pages for the `context` tool.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use fl_base::markdown::markdown_value;
use fl_base::paths::SessionPaths;
use fl_base::{BoxFuture, Error, Result, codes, task, utf16};
use fl_events::ToolResult;
use fl_events::page_command::{PageKind, PageRead, PageSearch};
use fl_events::tool::{Provenance, UntrustedSource};
use fl_ports::{PageAccess, PageArchive};
use serde_json::{Value, json};
use tokio::sync::OnceCell;

use super::files::{archive_file, page_numbers, text_lines};

/// The longest output in UTF-16 units.
const MAX_OUTPUT: usize = 32_000;
const READ_LINES: u64 = 200;
const MAX_MATCHES: u64 = 50;
/// How much of a line a match shows before the found text, and in all.
const BEFORE_MATCH: usize = 80;
const EXCERPT: usize = 600;

/// Finds the pages that a continued chat may read, in its journal.
pub type InitialPages = Box<dyn Fn() -> BoxFuture<'static, Result<BTreeSet<u64>>> + Send + Sync>;

pub(super) struct Archive {
    pub paths: SessionPaths,
    initial: Option<InitialPages>,
    loaded: OnceCell<BTreeSet<u64>>,
    written: Mutex<BTreeSet<u64>>,
}

impl Archive {
    pub fn new(paths: SessionPaths, initial: Option<InitialPages>) -> Self {
        Self {
            paths,
            initial,
            loaded: OnceCell::new(),
            written: Mutex::default(),
        }
    }

    /// A page of this session can always be read.
    pub fn add(&self, page: u64) {
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        written.insert(page);
    }

    /// Keeps the pages of the selected branch.
    async fn visible(&self, mut pages: Vec<u64>) -> Result<Vec<u64>> {
        if let Some(initial) = &self.initial {
            let loaded = self.loaded.get_or_try_init(initial).await?;
            let written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
            pages.retain(|page| loaded.contains(page) || written.contains(page));
        }
        Ok(pages)
    }

    async fn assert_visible(&self, page: u64) -> Result<()> {
        if self.visible(vec![page]).await?.is_empty() {
            let message = "Page is outside the selected conversation branch";
            return Err(Error::invalid(message));
        }
        Ok(())
    }

    /// The file, or nothing for a page without a transcript or one the session may not read.
    async fn readable(
        &self,
        page: u64,
        kind: PageKind,
        access: Option<&PageAccess>,
    ) -> Result<Option<PathBuf>> {
        let path = match archive_file(&self.paths, page, kind) {
            Ok(path) => path,
            Err(error) if kind == PageKind::Transcript && error.code == codes::NOT_FOUND => {
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        let allowed = match access {
            Some(access) => access(path.clone()).await,
            None => true,
        };
        Ok(allowed.then_some(path))
    }

    async fn list_pages(&self, access: Option<PageAccess>) -> Result<ToolResult> {
        let (mut rows, mut pages) = (Vec::new(), Vec::new());
        for page in self.visible(page_numbers(&self.paths)?).await? {
            if self
                .readable(page, PageKind::Summary, access.as_ref())
                .await?
                .is_none()
            {
                continue;
            }
            let transcript = self
                .readable(page, PageKind::Transcript, access.as_ref())
                .await?;
            let more = match transcript {
                Some(_) => " and transcript",
                None => " (legacy summary only)",
            };
            rows.push(format!("- Page {page}: summary{more}"));
            pages.push(page);
        }
        let output = if rows.is_empty() {
            "No readable archived pages yet.".to_owned()
        } else {
            rows.join("\n")
        };
        Ok(result(
            output,
            None,
            json!({ "kind": "context_pages", "pages": pages }),
        ))
    }

    async fn read_page(&self, input: PageRead, access: Option<PageAccess>) -> Result<ToolResult> {
        self.assert_visible(input.page).await?;
        let kind = input.kind.unwrap_or(PageKind::Summary);
        let path = archive_file(&self.paths, input.page, kind)?;
        if let Some(access) = access
            && !access(path.clone()).await
        {
            return Err(Error::new(
                codes::PERMISSION_DENIED,
                "Page archive read denied",
            ));
        }
        let offset = input.offset.unwrap_or(1).max(1);
        let limit = input.limit.unwrap_or(READ_LINES);
        let file = path.clone();
        let read = move || read_lines(&file, offset, limit);
        let (output, total) = task::blocking("page read", Box::new(read)).await?;
        let data = json!({
            "kind": "context_page",
            "page": input.page,
            "document": kind,
            "totalLines": total,
        });
        Ok(result(output, Some(&path), data))
    }

    async fn search_pages(
        &self,
        input: PageSearch,
        access: Option<PageAccess>,
    ) -> Result<ToolResult> {
        let pages = match input.page {
            Some(page) => {
                self.assert_visible(page).await?;
                vec![page]
            }
            None => self.visible(page_numbers(&self.paths)?).await?,
        };
        let mut files = Vec::new();
        for page in pages {
            for kind in [PageKind::Summary, PageKind::Transcript] {
                if let Some(path) = self.readable(page, kind, access.as_ref()).await? {
                    files.push((format!("Page {page} {}", kind.as_str()), path));
                }
            }
        }
        let limit = input.limit.unwrap_or(MAX_MATCHES);
        let query = input.query.clone();
        let search = move || search_files(&files, &query, limit);
        let (mut rows, truncated) = task::blocking("page search", Box::new(search)).await?;
        let count = rows.len();
        if truncated {
            rows.push("[More matches available; narrow query or select a page.]".to_owned());
        }
        let output = if rows.is_empty() {
            format!("No archived matches for {}.", markdown_value(&input.query))
        } else {
            rows.join("\n")
        };
        let data = json!({ "kind": "context_search", "count": count, "truncated": truncated });
        Ok(result(output, Some(&self.paths.pages), data))
    }
}

impl PageArchive for Archive {
    fn list(&self, access: Option<PageAccess>) -> BoxFuture<'_, ToolResult> {
        Box::pin(async { self.list_pages(access).await.unwrap_or_else(failure) })
    }

    fn read(&self, input: PageRead, access: Option<PageAccess>) -> BoxFuture<'_, ToolResult> {
        Box::pin(async { self.read_page(input, access).await.unwrap_or_else(failure) })
    }

    fn search(&self, input: PageSearch, access: Option<PageAccess>) -> BoxFuture<'_, ToolResult> {
        Box::pin(async {
            self.search_pages(input, access)
                .await
                .unwrap_or_else(failure)
        })
    }
}

fn failure(error: Error) -> ToolResult {
    ToolResult {
        error: Some(error.message),
        ..ToolResult::default()
    }
}

fn result(output: String, source: Option<&Path>, data: Value) -> ToolResult {
    ToolResult {
        provenance: source.map(|path| Provenance {
            source: UntrustedSource::File,
            reference: Some(path.to_string_lossy().into_owned()),
        }),
        data: Some(data),
        ..ToolResult::ok(output)
    }
}

/// Numbered lines from `offset` and the number of lines in the file.
fn read_lines(path: &Path, offset: u64, limit: u64) -> Result<(String, u64)> {
    let mut rows: Vec<String> = Vec::new();
    let (mut total, mut size) = (0, 0);
    text_lines(path, &mut |line| {
        total += 1;
        if total >= offset && (rows.len() as u64) < limit && size < MAX_OUTPUT {
            let text = utf16::head(line, MAX_OUTPUT - size);
            let clipped = text.len() < line.len();
            let note = if clipped {
                " [line clipped; use search]"
            } else {
                ""
            };
            let row = format!("{total}: {text}{note}");
            size += utf16::len(&row) + 1;
            rows.push(row);
        }
        true
    })?;
    if total > 0 && offset > total {
        return Err(Error::invalid(format!(
            "Offset exceeds {total} archive lines"
        )));
    }
    if rows.is_empty() {
        return Ok(("(empty archive)".to_owned(), total));
    }
    let end = offset + rows.len() as u64 - 1;
    if end < total {
        let next = end + 1;
        rows.push(format!(
            "[Showing lines {offset}-{end} of {total}; use offset={next} to continue.]"
        ));
    }
    Ok((rows.join("\n"), total))
}

/// The lines with `query`, and whether there are more of them.
fn search_files(
    files: &[(String, PathBuf)],
    query: &str,
    limit: u64,
) -> Result<(Vec<String>, bool)> {
    let mut rows: Vec<String> = Vec::new();
    let (mut size, mut truncated) = (0, false);
    for (name, path) in files {
        let mut number = 0;
        text_lines(path, &mut |line| {
            number += 1;
            let Some(found) = line.find(query) else {
                return true;
            };
            if rows.len() as u64 >= limit || size >= MAX_OUTPUT {
                truncated = true;
                return false;
            }
            let start = utf16::units_before(line, found).saturating_sub(BEFORE_MATCH);
            let excerpt = utf16::slice(line, start, start + EXCERPT);
            let more = if start > 0 { "..." } else { "" };
            let row = format!("{name}:{number}: {more}{excerpt}");
            size += utf16::len(&row) + 1;
            rows.push(row);
            true
        })?;
        if truncated {
            break;
        }
    }
    Ok((rows, truncated))
}
