//! What a line knows: its memory pages, the system prompt made from them and what changed since.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, Result, prompt, time, utf16};
use fl_proto_services::lines::{LINES_ATLAS_FOLDER, LinesFeedback, LinesLine};
use indexmap::IndexMap;
use tokio::sync::OnceCell;

use super::files::Saving;
use super::ledger::{Book, Ledger, LedgerKey};
use crate::frontmatter::split_page;
use crate::space::Space;

/// Gives every line there is now.
pub type Lines = Arc<dyn Fn() -> Vec<LinesLine> + Send + Sync>;

pub(super) const PAGES: [(&str, &str); 4] = [
    ("persona", "Persona"),
    ("profile", "Profile"),
    ("memory", "Memory index"),
    ("what-lands", "What lands"),
];

fn page_template(name: &str) -> String {
    match name {
        "persona" => prompt!("lines/home/persona.md"),
        "profile" => prompt!("lines/home/profile.md"),
        "memory" => prompt!("lines/home/memory.md"),
        _ => prompt!("lines/home/what-lands.md"),
    }
    .into_owned()
}

/// Fills the `{{name}}` places of a template.
pub fn render(template: &str, values: &[(&str, &str)]) -> String {
    let mut parts = template.trim().split("{{");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (name, rest) = part.split_once("}}").unwrap_or((part, ""));
        let value = values.iter().find(|(key, _)| *key == name);
        out.push_str(value.map_or("", |(_, value)| value));
        out.push_str(rest);
    }
    out
}

fn deadline() -> Abort {
    Abort::timeout(Duration::from_secs(20))
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
pub(super) struct State {
    pub(super) pending: IndexMap<String, String>,
    own: HashMap<String, String>,
    /// The system prompt, built once until something rewrites it.
    pub(super) frozen: Option<Arc<OnceCell<String>>>,
    pub(super) described: String,
    pub(super) rules: usize,
}

/// The memory of one line.
pub struct Memory {
    pub(super) folder: String,
    pub(super) book: Book,
    pub(super) space: Arc<Space>,
    pub(super) lines: Lines,
    pub(super) state: Mutex<State>,
}

impl Memory {
    /// The memory of the line in `book`, in the personal space of Atlas.
    pub fn new(book: Book, space: Arc<Space>, lines: Lines) -> Self {
        let folder = format!("{LINES_ATLAS_FOLDER}/{}/", lock(&book).line.id);
        Self {
            folder,
            book,
            space,
            lines,
            state: Default::default(),
        }
    }

    pub(super) fn book(&self) -> MutexGuard<'_, Ledger> {
        lock(&self.book)
    }

    /// Creates the pages that are missing.
    pub fn create(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let signal = deadline();
            let catalog = self.space.catalog(&signal).await?;
            let (name, session) = {
                let book = self.book();
                (book.line.name.clone(), book.session_id.clone())
            };
            for (page, _) in PAGES {
                let path = format!("{}{page}.md", self.folder);
                if catalog.entries.iter().any(|entry| entry.path == path) {
                    continue;
                }
                let text = render(&page_template(page), &[("name", &name)]);
                self.space
                    .agent_write(&path, &text, &session, "Initial memory", &signal)
                    .await?;
            }
            Ok(())
        })
    }

    /// The text of a memory page without its header; a page that was removed is empty.
    pub fn body<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let path = format!("{}{name}.md", self.folder);
            match self.space.read(&path, &deadline()).await {
                Ok(page) => Ok(split_page(&page.text)?.body.to_owned()),
                Err(error) if missing(&error) => Ok(String::new()),
                Err(error) => Err(error),
            }
        })
    }

    /// Notes a changed page or `lines.json` for the next turn; `by_tool` marks the line's own write.
    pub fn changed<'a>(&'a self, path: &'a str, by_tool: bool) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if lock(&self.state).frozen.is_none() {
                return Ok(());
            }
            let shared = format!("{LINES_ATLAS_FOLDER}/memory/");
            if path != "lines.json" && !path.starts_with(&self.folder) && !path.starts_with(&shared)
            {
                return Ok(());
            }
            if path == "lines.json" {
                let text = self.description();
                let mut state = lock(&self.state);
                // Most saves of lines.json change nothing the line knows about itself.
                if text != state.described {
                    let new = text.replacen("## Your line", "", 1);
                    let note = render(&prompt!("lines/line-changed.md"), &[("text", new.trim())]);
                    state.pending.insert(path.to_owned(), note);
                }
                state.described = text;
                return Ok(());
            }
            let page = self.space.read(path, &deadline()).await.ok();
            let mut state = lock(&self.state);
            if let Some(page) = &page {
                if state.own.get(path) == Some(&page.revision) {
                    return Ok(());
                }
                if by_tool {
                    state.own.insert(path.to_owned(), page.revision.clone());
                }
            }
            let author = if by_tool { "Lines" } else { "the person" };
            let text = page.as_ref().map_or("", |page| &page.text);
            let note = render(
                &prompt!("lines/memory-changed.md"),
                &[("path", path), ("author", author), ("text", text)],
            );
            state.pending.insert(path.to_owned(), note);
            Ok(())
        })
    }

    /// The notices for the next turn, each delivered once.
    pub fn notices(&self) -> (Vec<String>, Saving) {
        let mut notes: Vec<_> = lock(&self.state)
            .pending
            .drain(..)
            .map(|(_, text)| text)
            .collect();
        let mut book = self.book();
        let mut journal = false;
        for entry in &mut book.journal {
            if let Some(notice) = entry.notice.take_if(|notice| !notice.is_empty()) {
                notes.push(notice);
                journal = true;
            }
        }
        let saving: Saving = match journal {
            true => book.save(&[LedgerKey::Journal]),
            false => Box::pin(std::future::ready(Ok(()))),
        };
        (notes, saving)
    }

    /// Records the person's like or dislike of a message on the page of what lands.
    pub fn feedback<'a>(
        &'a self,
        id: &'a str,
        value: LinesFeedback,
        reason: Option<&'a str>,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let (said, previous) = {
                let book = self.book();
                let say = book
                    .journal
                    .iter()
                    .flat_map(|entry| &entry.says)
                    .find(|s| s.id == id);
                let say = say.ok_or_else(|| Error::invalid("Unknown message"))?;
                (say.args.text.clone(), say.feedback_line.clone())
            };
            let path = format!("{}what-lands.md", self.folder);
            let signal = deadline();
            let page = self.space.read(&path, &signal).await?;
            let verdict = if value == LinesFeedback::Like {
                "liked"
            } else {
                "disliked"
            };
            let why = reason
                .filter(|reason| !reason.is_empty())
                .map_or_else(String::new, |reason| format!(" ({reason})"));
            let day = time::local_date(time::now_ms());
            let line =
                format!("- {day}: {verdict}: {}{why}", utf16::head(&said, 80)).replace('\n', " ");
            let mut rows: Vec<&str> = page.text.trim_end().split('\n').collect();
            match previous.and_then(|old| rows.iter().position(|row| *row == old)) {
                Some(at) => rows[at] = &line,
                None => rows.push(&line),
            }
            let next = format!("{}\n", rows.join("\n"));
            self.space
                .write(&path, &next, Some(&page.revision), &signal)
                .await?;
            let saving = {
                let mut book = self.book();
                for entry in &mut book.journal {
                    let Some(say) = entry.says.iter_mut().find(|say| say.id == id) else {
                        continue;
                    };
                    say.feedback_line = Some(line);
                    say.result.feedback = Some(value);
                    entry.feedback = Some(value);
                    entry.feedback_reason = reason.map(str::to_owned);
                    break;
                }
                book.save(&[LedgerKey::Journal])
            };
            saving.await
        })
    }
}

fn missing(error: &Error) -> bool {
    error
        .io_error()
        .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound)
}
