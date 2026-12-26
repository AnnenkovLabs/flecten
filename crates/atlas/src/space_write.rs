//! Writing documents: revisions, proposals and the links that follow a new title.

use std::path::Path;

use fl_base::fs::write_atomic;
use fl_base::json::stringify_pretty;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_proto_services::atlas::{AtlasAuthor, AtlasKind, AtlasProposal};
use indexmap::IndexMap;

use crate::catalog::Catalog;
use crate::files::{
    AtlasCode, DocumentKind, atlas_error, checked_path, document_kind, invalid_path, locked,
    optional_text, revision, text,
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
    /// The page is the person's, so the change waits for them.
    Proposed(Box<AtlasProposal>),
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
        let previous = match (&base, kind) {
            (Some(base), DocumentKind::Page) => Some(file_page(path, &file, base)?.meta),
            _ => None,
        };
        let result = match (&request, base) {
            (
                Request::Agent {
                    session_id,
                    summary,
                },
                Some(base),
            ) if previous
                .as_ref()
                .is_some_and(|meta| meta.author == AtlasAuthor::User) =>
            {
                let proposal = NewProposal {
                    space: self.space,
                    path: path.to_owned(),
                    session_id: Some((*session_id).to_owned()),
                    summary: (*summary).to_owned(),
                    base_revision: current,
                    base,
                    text: next_text.to_owned(),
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
                    DocumentKind::Canvas => {
                        let value = serde_json::to_value(canvas(next_text)?)
                            .map_err(|error| Error::internal(error.to_string()))?;
                        stringify_pretty(&value)
                    }
                };
                let revision = revision(&next);
                write_atomic(&file, next.into_bytes(), None, signal).await?;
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
            let old = catalog.as_ref().and_then(|catalog| {
                let entry = catalog
                    .entries
                    .iter()
                    .find(|entry| entry.path == path && entry.kind == AtlasKind::Page)?;
                (catalog.names.get(&entry.title).map(String::as_str) == Some(path))
                    .then_some((catalog, &entry.title))
            });
            let Some((catalog, title)) = old else {
                return Ok(revision);
            };
            let after = self.catalog(signal).await?;
            let now = after.entries.iter().find(|entry| entry.path == path);
            if now.map(|entry| &entry.title) != Some(title) {
                let stem = path.strip_suffix(".md").unwrap_or(path);
                let rewrites = IndexMap::from([(format!("[[{title}]]"), format!("[[{stem}]]"))]);
                self.relink(
                    catalog,
                    &rewrites,
                    &|page| page.to_owned(),
                    Some(path),
                    signal,
                )
                .await?;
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

    async fn rewrite(
        &self,
        path: &str,
        signal: &Abort,
        change: &(dyn Fn(&Path, &str) -> Result<String> + Sync),
    ) -> Result<()> {
        let file = checked_path(&self.root, Some(path))?;
        let _lock = locked(&file, &self.locks, signal).await?;
        let file = checked_path(&self.root, Some(path))?;
        let next = change(&file, &text(&file)?)?;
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
                    body: None,
                };
                write_page(path, source, meta.author, Some(&meta), edits)
            };
            self.rewrite(path, signal, &change).await
        })
    }

    /// Replaces wiki links in every page that has one of them.
    pub(crate) async fn relink(
        &self,
        catalog: &Catalog,
        rewrites: &IndexMap<String, String>,
        moved: &(dyn Fn(&str) -> String + Sync),
        except: Option<&str>,
        signal: &Abort,
    ) -> Result<()> {
        if rewrites.is_empty() {
            return Ok(());
        }
        for (path, links) in &catalog.pages {
            let named = links
                .wiki
                .iter()
                .any(|name| rewrites.contains_key(&format!("[[{name}]]")));
            if Some(path.as_str()) == except || !named {
                continue;
            }
            let next = moved(path);
            let change = |file: &Path, source: &str| {
                let page = file_page(path, file, source)?;
                let mut body = page.body;
                for (before, after) in rewrites {
                    body = body.replace(before, after);
                }
                let edits = PageEdits {
                    sessions: None,
                    body: Some(&body),
                };
                write_page(&next, source, page.meta.author, Some(&page.meta), edits)
            };
            self.rewrite(&next, signal, &change).await?;
        }
        Ok(())
    }
}
