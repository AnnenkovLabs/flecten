//! One space: its cached catalog and what is read from it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use fl_base::{Abort, BoxFuture, Error, Result, abortable, task};
use fl_proto_services::atlas::{AtlasBoard, AtlasBoardMeta, AtlasDocument, LocalAtlasSpace};

use crate::boards::{board_meta, board_path, card_path, read_board, save_board};
use crate::card::{CardInput, SavedCard, save_card};
use crate::catalog::{Catalog, outdated};
use crate::files::{DocumentKind, checked_path, document_kind, locked, revision, utf8_text};
use crate::frontmatter::file_page;
use crate::proposals::{Proposals, wire};
use crate::scan::{ParsedFiles, canvas, scan};
use crate::watch::{Emit, Watch};

#[derive(Default)]
struct Cache {
    catalog: Option<(u64, Arc<Catalog>)>,
    parsed: ParsedFiles,
}

/// One folder of documents: of a project or of the person.
pub struct Space {
    pub(crate) space: LocalAtlasSpace,
    pub(crate) root: PathBuf,
    pub(crate) project: Option<PathBuf>,
    pub(crate) proposals: Arc<Proposals>,
    pub(crate) locks: PathBuf,
    cache: tokio::sync::Mutex<Cache>,
    /// Moves at every change, which makes the cached catalog old.
    generation: Arc<AtomicU64>,
    watch: Mutex<Option<Watch>>,
    /// The revision each chat last saw of a file, by chat and path.
    seen: Mutex<HashMap<(String, String), String>>,
}

impl Space {
    pub(crate) fn new(
        space: LocalAtlasSpace,
        root: PathBuf,
        project: Option<PathBuf>,
        proposals: Arc<Proposals>,
        locks: PathBuf,
    ) -> Self {
        Self {
            space,
            root,
            project,
            proposals,
            locks,
            cache: Default::default(),
            generation: Default::default(),
            watch: Default::default(),
            seen: Default::default(),
        }
    }

    /// The folder of this space.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Which of the two spaces this is.
    pub fn key(&self) -> LocalAtlasSpace {
        self.space
    }

    pub(crate) fn watch(&self, emit: Emit) {
        let watch = Watch::start(self.root.clone(), self.space, self.generation.clone(), emit);
        *self.watch.lock().unwrap_or_else(PoisonError::into_inner) = Some(watch);
    }

    pub(crate) fn close(&self) {
        self.watch
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }

    /// Notes the version of `path` a chat was shown: an agent writes over no other.
    pub fn saw(&self, session_id: &str, path: &str, revision: &str) {
        let key = (session_id.to_owned(), path.to_owned());
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.insert(key, revision.to_owned());
    }

    pub(crate) fn seen_by(&self, session_id: &str, path: &str) -> Option<String> {
        let key = (session_id.to_owned(), path.to_owned());
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.get(&key).cloned()
    }

    /// Says that `path` was written, so that it is read again.
    pub fn changed(&self, path: &str) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        if let Some(watch) = &*self.watch.lock().unwrap_or_else(PoisonError::into_inner) {
            watch.changed(path);
        }
    }

    /// Without a watch of the system nothing says that the cached catalog is old.
    fn hears_changes(&self) -> bool {
        let watch = self.watch.lock().unwrap_or_else(PoisonError::into_inner);
        watch.as_ref().is_some_and(Watch::is_live)
    }

    async fn scanned(&self) -> Result<Arc<Catalog>> {
        let mut cache = self.cache.lock().await;
        let generation = self.generation.load(Ordering::SeqCst);
        if let Some((known, catalog)) = &cache.catalog
            && *known == generation
            && self.hears_changes()
        {
            return Ok(catalog.clone());
        }
        let root = self.root.clone();
        let space = wire(self.space);
        let mut parsed = std::mem::take(&mut cache.parsed);
        // The scan has no signal of its own caller, so that one leaving does not fail the others.
        let work = task::blocking(
            "atlas scan",
            Box::new(move || {
                let catalog = scan(&root, space, &mut parsed, &Abort::new())?;
                Ok((Arc::new(catalog), parsed))
            }),
        );
        let (catalog, parsed) = work.await?;
        cache.parsed = parsed;
        cache.catalog = Some((generation, catalog.clone()));
        Ok(catalog)
    }

    /// The content of the space, read again only after a change.
    pub fn catalog<'a>(&'a self, signal: &'a Abort) -> BoxFuture<'a, Result<Arc<Catalog>>> {
        abortable(Box::pin(self.scanned()), signal)
    }

    /// One page or canvas with what links to it.
    pub fn read<'a>(
        &'a self,
        path: &'a str,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<AtlasDocument>> {
        Box::pin(async move {
            signal.check()?;
            let kind = document_kind(path)?;
            let file = checked_path(&self.root, Some(path))?;
            let text = utf8_text(&file)?;
            let meta = match kind {
                DocumentKind::Page => Some(file_page(path, &file, &text)?.meta),
                DocumentKind::Canvas => {
                    canvas(&text)?;
                    None
                }
            };
            let catalog = self.catalog(signal).await?;
            let proposals = self
                .proposals
                .list(Some(self.space), Some(path), signal)
                .await?;
            let (backlinks, stale) = match &meta {
                Some(meta) => (
                    catalog.backlinks(path),
                    outdated(self.project.as_deref(), meta, signal).await?,
                ),
                None => Default::default(),
            };
            Ok(AtlasDocument {
                space: wire(self.space),
                path: path.to_owned(),
                revision: revision(&text),
                text,
                backlinks,
                outdated: stale,
                proposals: proposals.len() as u64,
            })
        })
    }

    /// A board with its cards.
    pub fn board<'a>(
        &'a self,
        path: &'a str,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<AtlasBoard>> {
        Box::pin(async move { read_board(&self.root, wire(self.space), path, signal) })
    }

    /// Creates a board or changes its name and columns; returns the new revision.
    pub fn save_board<'a>(
        &'a self,
        path: &'a str,
        board: AtlasBoardMeta,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let file = format!("{}/board.json", board_path(path)?);
            let target = checked_path(&self.root, Some(&file))?;
            let _lock = locked(&target, &self.locks, signal).await?;
            let revision = save_board(&self.root, path, board, signal).await?;
            self.changed(&file);
            Ok(revision)
        })
    }

    /// Creates or changes a card. `session_id` marks the write of an agent.
    pub fn card<'a>(
        &'a self,
        board: &'a str,
        input: CardInput,
        session_id: Option<&'a str>,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<SavedCard>> {
        Box::pin(async move {
            let mut fields = input.fields()?;
            let id = fields
                .get("id")
                .and_then(|id| id.as_str())
                .map_or_else(fl_base::hash::uuid, str::to_owned);
            let path = card_path(board, &id)?;
            let columns = board_meta(&self.root, board)?.columns;
            // A card outside every column vanishes from the board.
            if session_id.is_some()
                && let Some(status) = fields.get("status").and_then(|status| status.as_str())
                && !columns.iter().any(|column| column.id == status)
            {
                let known: Vec<_> = columns
                    .iter()
                    .map(|column| format!("{} ({})", column.id, column.title))
                    .collect();
                return Err(Error::invalid(format!(
                    "Unknown status \"{status}\". Use a column id: {}.",
                    known.join(", ")
                )));
            }
            fields.insert("id".into(), id.into());
            let target = checked_path(&self.root, Some(&path))?;
            let _lock = locked(&target, &self.locks, signal).await?;
            let saved = save_card(&self.root, board, fields, session_id, signal).await?;
            self.changed(&path);
            Ok(saved)
        })
    }
}
