//! Deleted documents, kept outside the space until restored.

use std::fs;
use std::path::{Path, PathBuf};

use fl_base::fs::{EntryKind, write_atomic};
use fl_base::json::stringify_pretty;
use fl_base::{Abort, BoxFuture, Error, Result, hash, time};
use fl_proto_services::atlas::{AtlasKind, AtlasTrashItem, AtlasTrashKind, LocalAtlasSpace};

use crate::boards::{card_location, parse_json};
use crate::files::{
    checked_path, children, exists, locked, not_found, page_companion, rename_pair, root_path,
    segment, text,
};
use crate::frontmatter::split_page;
use crate::space::Space;

fn read_item(directory: &Path) -> Option<AtlasTrashItem> {
    let file = checked_path(directory, Some("item.json")).ok()?;
    AtlasTrashItem::parse(parse_json(&text(&file).ok()?).ok()?).ok()
}

fn card_title(file: &Path, id: &str) -> String {
    let title = text(file).ok().and_then(|text| {
        let fields = split_page(&text).ok()?.fields;
        let title = fields.get("title")?.as_str()?.to_owned();
        (1..=160)
            .contains(&fl_base::utf16::len(&title))
            .then_some(title)
    });
    title.unwrap_or_else(|| id.to_owned())
}

fn create_parent(path: &Path) -> Result<()> {
    match path.parent() {
        Some(parent) => {
            fs::create_dir_all(parent).map_err(|error| Error::file("create", parent, error))
        }
        None => Ok(()),
    }
}

fn kind(kind: AtlasKind) -> AtlasTrashKind {
    match kind {
        AtlasKind::Page => AtlasTrashKind::Page,
        AtlasKind::Board => AtlasTrashKind::Board,
        AtlasKind::Canvas => AtlasTrashKind::Canvas,
        AtlasKind::Folder => AtlasTrashKind::Folder,
    }
}

impl Space {
    fn trash_root(&self) -> Result<PathBuf> {
        let parent = match self.space {
            LocalAtlasSpace::Personal => &self.locks,
            LocalAtlasSpace::Project => self.proposals.state(),
        };
        root_path(parent, "atlas-trash")
    }

    /// Moves a document, folder, board or card to the trash and returns its id there.
    pub fn trash<'a>(&'a self, path: &'a str, signal: &'a Abort) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let source = checked_path(&self.root, Some(path))?;
            let deleted_at = time::now_iso();
            let unique = hash::uuid();
            let id = format!("{}-{}", deleted_at.replace(':', "-"), &unique[..8]);
            let directory = checked_path(&self.trash_root()?, Some(&id))?;
            let _directory = locked(&directory, &self.locks, signal).await?;
            let _source = locked(&source, &self.locks, signal).await?;
            if !source.exists() {
                return Err(not_found());
            }
            let (kind, title) = match card_location(path) {
                Some(card) => (AtlasTrashKind::Card, card_title(&source, &card.id)),
                None => {
                    let catalog = self.catalog(signal).await?;
                    let entry = catalog.entries.iter().find(|item| item.path == path);
                    let entry = entry.ok_or_else(not_found)?;
                    (kind(entry.kind), entry.title.clone())
                }
            };
            let item = AtlasTrashItem {
                id: id.clone(),
                path: path.to_owned(),
                kind,
                title,
                deleted_at,
            };
            let companion = match kind {
                AtlasTrashKind::Page => page_companion(&self.root, path)?,
                _ => None,
            };
            let files = checked_path(&directory, Some("files"))?;
            let target = checked_path(&files, Some(path))?;
            let pair = match &companion {
                Some(folder) => Some((
                    checked_path(&self.root, Some(folder))?,
                    checked_path(&files, Some(folder))?,
                )),
                None => None,
            };
            let value =
                serde_json::to_value(&item).map_err(|error| Error::internal(error.to_string()))?;
            let record = checked_path(&directory, Some("item.json"))?;
            write_atomic(&record, stringify_pretty(&value).into_bytes(), None, signal).await?;
            let moved =
                create_parent(&target).and_then(|()| rename_pair(&source, &target, pair.as_ref()));
            if let Err(error) = moved {
                if !target.exists() && pair.as_ref().is_none_or(|(_, to)| !to.exists()) {
                    // The record of a move that did not happen; the move's failure is the news.
                    let _ = fs::remove_dir_all(&directory);
                }
                return Err(error);
            }
            self.changed(path);
            if let Some(folder) = &companion {
                self.changed(folder);
            }
            Ok(id)
        })
    }

    /// What is in the trash, newest first.
    pub fn trash_list<'a>(
        &'a self,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<Vec<AtlasTrashItem>>> {
        Box::pin(async move {
            let root = checked_path(&self.trash_root()?, None)?;
            let mut items = Vec::new();
            for directory in children(&root)? {
                signal.check()?;
                if directory.kind != EntryKind::Dir {
                    continue;
                }
                items.extend(read_item(&checked_path(&root, Some(&directory.name))?));
            }
            items.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
            Ok(items)
        })
    }

    /// Brings an item back, under a numbered name when its own is taken. Returns its path.
    pub fn restore<'a>(&'a self, id: &'a str, signal: &'a Abort) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let directory = checked_path(&self.trash_root()?, Some(segment(id)?))?;
            let _directory = locked(&directory, &self.locks, signal).await?;
            let item = read_item(&directory).ok_or_else(not_found)?;
            let files = checked_path(&directory, Some("files"))?;
            let source = checked_path(&files, Some(&item.path))?;
            let companion = match item.kind {
                AtlasTrashKind::Page => page_companion(&files, &item.path)?,
                _ => None,
            };
            let card = (item.kind == AtlasTrashKind::Card)
                .then(|| card_location(&item.path))
                .flatten();
            if let Some(card) = &card {
                let board = format!("{}/board.json", card.board);
                if !checked_path(&self.root, Some(&board))?.exists() {
                    return Err(not_found());
                }
            }
            let name_at = item.path.rfind('/').map_or(0, |at| at + 1);
            let dot = item.path[name_at..]
                .rfind('.')
                .filter(|&at| at > 0)
                .map_or(item.path.len(), |at| name_at + at);
            let (name, extension) = item.path.split_at(dot);
            for index in 1u32.. {
                signal.check()?;
                let path = match index {
                    1 => item.path.clone(),
                    _ => format!("{name} {index}{extension}"),
                };
                let target = checked_path(&self.root, Some(&path))?;
                let folder = companion
                    .as_ref()
                    .map(|_| path.strip_suffix(".md").unwrap_or(&path).to_owned());
                let pair = match (&companion, &folder) {
                    (Some(old), Some(new)) => Some((
                        checked_path(&files, Some(old))?,
                        checked_path(&self.root, Some(new))?,
                    )),
                    _ => None,
                };
                let _target = locked(&target, &self.locks, signal).await?;
                if target.exists() || pair.as_ref().is_some_and(|(_, to)| to.exists()) {
                    // A card's file is named by its id, so it cannot take another name.
                    if card.is_some() {
                        return Err(exists());
                    }
                    continue;
                }
                create_parent(&target)?;
                rename_pair(&source, &target, pair.as_ref())?;
                self.changed(&path);
                if let Some(folder) = &folder {
                    self.changed(folder);
                }
                fs::remove_dir_all(&directory)
                    .map_err(|error| Error::file("remove", &directory, error))?;
                return Ok(path);
            }
            Err(exists())
        })
    }
}
