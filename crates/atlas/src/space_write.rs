//! Writing documents: revisions, proposals and the links that follow a new title.

use std::path::Path;

use fl_base::fs::write_atomic;
use fl_base::json::stringify_pretty;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_ports::refusal_with;
use fl_proto_services::atlas::{AtlasAuthor, AtlasProposal};
use serde_json::json;

use crate::files::{
    AtlasCode, DocumentKind, atlas_error, checked_path, document_kind, invalid_path, locked,
    optional_text, revision, utf8_text,
};
use crate::frontmatter::{PageEdits, file_page, write_page};
use crate::proposals::NewProposal;
use crate::scan::canvas;
use crate::space::Space;

/// What became of a write of an agent.
#[derive(Debug, Clone, PartialEq)]
pub enum WriteResult {
    Saved {
        revision: String,
    },
    /// The page or canvas is the person's, so the change waits for them.
    Proposed(Box<AtlasProposal>),
}

/// The checked text of a canvas as `author` leaves it on disk.
fn canvas_file(text: &str, author: AtlasAuthor) -> Result<String> {
    let mut next = canvas(text)?;
    next.extra.insert("author".into(), json!(author.as_str()));
    let value = serde_json::to_value(next).map_err(|error| Error::internal(error.to_string()))?;
    Ok(stringify_pretty(&value))
}

enum Request<'a> {
    Person {
        expected: Option<&'a str>,
    },
    Agent {
        session_id: &'a str,
        summary: &'a str,
    },
}

impl Space {
    async fn put(
        &self,
        path: &str,
        next_text: &str,
        request: Request<'_>,
        signal: &Abort,
    ) -> Result<WriteResult> {
        let kind = document_kind(path)?;
        let file = checked_path(&self.root, Some(path))?;
        let _lock = locked(&file, &self.locks, signal).await?;
        let file = checked_path(&self.root, Some(path))?;
        let base = optional_text(&file)?;
        let current = base.as_deref().map(revision);
        if let Request::Person { expected } = request
            && expected != current.as_deref()
        {
            let code = if expected.is_none() {
                AtlasCode::Exists
            } else {
                AtlasCode::Conflict
            };
            return Err(atlas_error(code, Some(current.as_deref())));
        }
        // An agent writes over the version it was shown and no other.
        if let Request::Agent { session_id, .. } = request
            && current.is_some()
            && self.seen_by(session_id, path) != current
        {
            let message = format!(
                "{path} changed since you read it, or you have not read it. Read it with operation \
                 read and write your change on top of what is there now."
            );
            let fields = [("revision".to_owned(), json!(current))];
            let code = AtlasCode::Conflict.as_str();
            return Err(refusal_with(code, &message, fields.into_iter().collect()));
        }
        let previous = match (&base, kind) {
            (Some(base), DocumentKind::Page) => Some(file_page(path, &file, base)?.meta),
            _ => None,
        };
        // A canvas says whose it is; one that does not was drawn by hand or elsewhere.
        let persons = match (&base, kind) {
            (Some(base), DocumentKind::Canvas) => !canvas(base).is_ok_and(|old| {
                old.extra.get("author").and_then(|author| author.as_str())
                    == Some(AtlasAuthor::Agent.as_str())
            }),
            _ => previous
                .as_ref()
                .is_some_and(|meta| meta.author == AtlasAuthor::User),
        };
        let result = match (&request, base) {
            (
                Request::Agent {
                    session_id,
                    summary,
                },
                Some(base),
            ) if persons => {
                // Both sides of a canvas are shown in one layout, so the review reads as a change.
                let (base, next_text) = match kind {
                    DocumentKind::Canvas => (
                        canvas_file(&base, AtlasAuthor::User).unwrap_or(base),
                        canvas_file(next_text, AtlasAuthor::User)?,
                    ),
                    DocumentKind::Page => (base, next_text.to_owned()),
                };
                let proposal = NewProposal {
                    space: self.space,
                    path: path.to_owned(),
                    session_id: Some((*session_id).to_owned()),
                    summary: (*summary).to_owned(),
                    base_revision: current,
                    base,
                    text: next_text,
                };
                let proposal = self.proposals.add(proposal, signal).await?;
                WriteResult::Proposed(Box::new(proposal))
            }
            _ => {
                let author = match request {
                    Request::Agent { .. } => AtlasAuthor::Agent,
                    Request::Person { .. } => AtlasAuthor::User,
                };
                let next = match kind {
                    DocumentKind::Page => write_page(
                        path,
                        next_text,
                        author,
                        previous.as_ref(),
                        PageEdits::default(),
                    )?,
                    // Whoever wrote last owns it: the person takes over by saving.
                    DocumentKind::Canvas => canvas_file(next_text, author)?,
                };
                let revision = revision(&next);
                write_atomic(&file, next.into_bytes(), None, signal).await?;
                if let Request::Agent { session_id, .. } = request {
                    self.saw(session_id, path, &revision);
                }
                WriteResult::Saved { revision }
            }
        };
        self.changed(path);
        Ok(result)
    }

    /// The person's write; `expected` is the revision it replaces, nothing for a new file.
    pub fn write<'a>(
        &'a self,
        path: &'a str,
        next_text: &'a str,
        expected: Option<&'a str>,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            // Links may name the page by its title: a new title takes them along.
            let catalog = match expected {
                Some(_) => Some(self.catalog(signal).await?),
                None => None,
            };
            let request = Request::Person { expected };
            let WriteResult::Saved { revision } =
                self.put(path, next_text, request, signal).await?
            else {
                return Err(Error::internal("a person's write became a proposal"));
            };
            if let Some(catalog) = catalog {
                let after = self.catalog(signal).await?;
                if let Some(now) = after.entries.iter().find(|entry| entry.path == path) {
                    self.retitled(&catalog, path, &now.title, signal).await?;
                }
            }
            Ok(revision)
        })
    }

    /// An agent's write: a page of the person gets a proposal instead.
    pub fn agent_write<'a>(
        &'a self,
        path: &'a str,
        next_text: &'a str,
        session_id: &'a str,
        summary: &'a str,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(self.put(
            path,
            next_text,
            Request::Agent {
                session_id,
                summary,
            },
            signal,
        ))
    }

    pub(crate) async fn rewrite(
        &self,
        path: &str,
        signal: &Abort,
        change: &(dyn Fn(&Path, &str) -> Result<String> + Sync),
    ) -> Result<()> {
        let file = checked_path(&self.root, Some(path))?;
        let _lock = locked(&file, &self.locks, signal).await?;
        let file = checked_path(&self.root, Some(path))?;
        let next = change(&file, &utf8_text(&file)?)?;
        write_atomic(&file, next.into_bytes(), None, signal).await?;
        self.changed(path);
        Ok(())
    }

    /// Adds a chat to the `sessions` of a page.
    pub fn link<'a>(
        &'a self,
        path: &'a str,
        session_id: &'a str,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if document_kind(path)? != DocumentKind::Page {
                return Err(invalid_path());
            }
            let change = |file: &Path, source: &str| {
                let meta = file_page(path, file, source)?.meta;
                let mut sessions = meta.sessions.clone().unwrap_or_default();
                sessions.push(session_id.to_owned());
                let sessions: indexmap::IndexSet<_> = sessions.into_iter().collect();
                let sessions: Vec<_> = sessions.into_iter().collect();
                let edits = PageEdits {
                    sessions: Some(&sessions),
                    ..PageEdits::default()
                };
                write_page(path, source, meta.author, Some(&meta), edits)
            };
            self.rewrite(path, signal, &change).await
        })
    }
}
