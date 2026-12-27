//! Reading a space from disk. Only files that changed are parsed again.

use std::collections::HashMap;
use std::fs::Metadata;
use std::path::Path;
use std::sync::Arc;

use fl_base::fs::EntryKind;
use fl_base::{Abort, Result};
use fl_proto_services::atlas::{AtlasCanvas, AtlasEntry, AtlasKind, AtlasSpace};

use crate::boards::{board_meta, parse_json};
use crate::catalog::{Catalog, page_names};
use crate::excerpt::page_excerpt;
use crate::files::{checked_path, children, text, utf8_text};
use crate::frontmatter::file_page;
use crate::links::{PageLinks, page_links};

/// Personal folders the products keep, by the name a person knows.
const PRODUCTS: [(&str, &str); 2] = [
    ("flamewake", "Flamewake"),
    (fl_proto_services::lines::LINES_ATLAS_FOLDER, "Lines"),
];

pub(crate) struct Parsed {
    stamp: (u64, u128, u64),
    entry: AtlasEntry,
    /// Searchable text: the page body, or what the canvas shows, a line per card.
    text: Arc<str>,
    links: Option<PageLinks>,
}

/// Parsed files of one space by path.
pub(crate) type ParsedFiles = HashMap<String, Parsed>;

#[cfg(unix)]
fn stamp(meta: &Metadata) -> (u64, u128, u64) {
    use std::os::unix::fs::MetadataExt;
    let changed = i128::from(meta.ctime()) * 1_000_000_000 + i128::from(meta.ctime_nsec());
    (meta.ino(), changed.unsigned_abs(), meta.len())
}

#[cfg(not(unix))]
fn stamp(meta: &Metadata) -> (u64, u128, u64) {
    let changed = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    (0, changed, meta.len())
}

pub(crate) fn canvas(text: &str) -> Result<AtlasCanvas> {
    AtlasCanvas::parse(parse_json(text)?)
        .map_err(|issue| fl_base::Error::invalid(issue.to_string()))
}

fn canvas_text(text: &str) -> String {
    // A damaged canvas stays in the list and reports its error when opened.
    let Ok(canvas) = canvas(text) else {
        return String::new();
    };
    let nodes = canvas.nodes.iter().filter_map(|node| {
        node.text(match node.node_type.as_str() {
            "text" => "text",
            "file" => "file",
            "link" => "url",
            _ => "label",
        })
    });
    let edges = canvas.edges.iter().filter_map(|edge| edge.label.as_deref());
    let shown: Vec<_> = nodes.chain(edges).filter(|text| !text.is_empty()).collect();
    shown.join("\n")
}

fn blank(path: &str, kind: AtlasKind, title: String) -> AtlasEntry {
    AtlasEntry {
        path: path.to_owned(),
        kind,
        title,
        icon: None,
        page_type: None,
        author: None,
        updated: None,
        tags: None,
        status: None,
        due: None,
        milestone: None,
        excerpt: None,
    }
}

fn parse_file(path: &str, file: &Path, stamp: (u64, u128, u64)) -> Result<Parsed> {
    // Text in another encoding is shown as far as it reads; nothing rewrites it.
    let (source, utf8) = match utf8_text(file) {
        Ok(source) => (source, true),
        Err(_) => (text(file)?, false),
    };
    if let Some(stem) = path.strip_suffix(".canvas") {
        let title = stem.rsplit('/').next().unwrap_or(stem);
        let entry = blank(path, AtlasKind::Canvas, title.to_owned());
        return Ok(Parsed {
            stamp,
            entry,
            text: canvas_text(&source).into(),
            links: None,
        });
    }
    let page = file_page(path, file, &source)?;
    let excerpt = page_excerpt(&page.body);
    let meta = page.meta;
    let entry = AtlasEntry {
        icon: meta.icon,
        page_type: Some(meta.page_type),
        author: Some(meta.author),
        updated: Some(meta.updated),
        tags: meta.tags,
        status: meta.status,
        due: meta.due,
        milestone: meta.milestone,
        excerpt: (!excerpt.is_empty()).then_some(excerpt),
        ..blank(path, AtlasKind::Page, meta.title)
    };
    // A page with an invalid header is listed, but a move must not try to rewrite its links.
    let links = (page.valid && utf8).then(|| page_links(path, &page.body));
    Ok(Parsed {
        stamp,
        entry,
        text: page.body.into(),
        links,
    })
}

struct Scan<'a> {
    root: &'a Path,
    space: AtlasSpace,
    signal: &'a Abort,
    parsed: &'a mut ParsedFiles,
    catalog: Catalog,
}

impl Scan<'_> {
    fn folder(&mut self, folder: Option<&str>) -> Result<()> {
        for item in children(&checked_path(self.root, folder)?)? {
            self.signal.check()?;
            let path = match folder {
                Some(folder) => format!("{folder}/{}", item.name),
                None => item.name.clone(),
            };
            // One odd name must not hide the rest of the space.
            let Ok(target) = checked_path(self.root, Some(&path)) else {
                continue;
            };
            match item.kind {
                EntryKind::Dir if folder == Some("boards") && self.has_board(&path) => {
                    self.board(&path, &item.name);
                }
                EntryKind::Dir => {
                    let title = PRODUCTS
                        .iter()
                        .find(|(name, _)| self.space == AtlasSpace::Personal && *name == path)
                        .map_or(item.name.as_str(), |(_, title)| title);
                    let entry = blank(&path, AtlasKind::Folder, title.to_owned());
                    self.catalog.entries.push(entry);
                    self.folder(Some(&path))?;
                }
                EntryKind::File if path.ends_with(".canvas") || path.ends_with(".md") => {
                    self.file(path, &target);
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn has_board(&self, path: &str) -> bool {
        checked_path(self.root, Some(&format!("{path}/board.json"))).is_ok_and(|file| file.exists())
    }

    fn board(&mut self, path: &str, name: &str) {
        // A damaged board stays in the list under its folder name and reports its error when opened.
        let board = board_meta(self.root, path).ok();
        let mut entry = blank(path, AtlasKind::Board, name.to_owned());
        if let Some(board) = board {
            entry.title = board.name;
            entry.updated = Some(board.updated_at);
            entry.icon = board.icon;
        }
        self.catalog.entries.push(entry);
    }

    fn file(&mut self, path: String, file: &Path) {
        // Taken before the read: a write in between changes the stamp and is read next time.
        let Ok(meta) = std::fs::metadata(file) else {
            return;
        };
        let now = stamp(&meta);
        if self
            .parsed
            .get(&path)
            .is_none_or(|known| known.stamp != now)
        {
            // A file removed or unreadable since the listing is left out.
            let Ok(parsed) = parse_file(&path, file, now) else {
                return;
            };
            self.parsed.insert(path.clone(), parsed);
        }
        let Some(known) = self.parsed.get(&path) else {
            return;
        };
        self.catalog.entries.push(known.entry.clone());
        self.catalog
            .documents
            .insert(path.clone(), known.text.clone());
        if let Some(links) = &known.links {
            self.catalog.pages.insert(path.clone(), links.clone());
        }
        if known.entry.kind == AtlasKind::Page {
            for name in page_names(&known.entry) {
                let name = name.to_lowercase();
                self.catalog
                    .names
                    .entry(name)
                    .or_insert_with(|| path.clone());
            }
        }
    }
}

pub(crate) fn scan(
    root: &Path,
    space: AtlasSpace,
    parsed: &mut ParsedFiles,
    signal: &Abort,
) -> Result<Catalog> {
    let exists = checked_path(root, None)?.exists();
    let catalog = Catalog {
        space,
        root: root.to_string_lossy().into_owned(),
        exists,
        entries: Vec::new(),
        pages: Default::default(),
        names: HashMap::new(),
        documents: HashMap::new(),
    };
    let mut scan = Scan {
        root,
        space,
        signal,
        parsed,
        catalog,
    };
    if exists {
        scan.folder(None)?;
    }
    let catalog = scan.catalog;
    parsed.retain(|path, _| catalog.documents.contains_key(path));
    Ok(catalog)
}
