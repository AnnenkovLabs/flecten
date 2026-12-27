//! What follows a document that takes another name: `[[names]]`, relative links, cards of a canvas
//! and the `milestone` of pages and tasks.

use std::path::Path;

use fl_base::json::stringify_pretty;
use fl_base::{Abort, Result};
use fl_proto_services::atlas::{AtlasKind, AtlasPageType};
use serde_json::Value;

use crate::boards::parse_json;
use crate::card::CardInput;
use crate::catalog::Catalog;
use crate::files::{checked_path, utf8_text};
use crate::frontmatter::{PageEdits, file_page, write_page};
use crate::links::{decode, normalize, relative, splice, url_spans, wiki_spans};
use crate::space::Space;

fn stem(path: &str) -> &str {
    path.strip_suffix(".md").unwrap_or(path)
}

fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// The new inside of `[[..]]` on a page, or nothing when the link stays.
type Wiki<'a> = dyn Fn(&str) -> Option<String> + Sync + 'a;
/// The new address of a link or image of a page, or nothing when it stays.
type Url<'a> = dyn Fn(&str, &str) -> Option<String> + Sync + 'a;

fn rewritten(path: &str, body: &str, wiki: &Wiki<'_>, url: &Url<'_>) -> Option<String> {
    let mut edits: Vec<_> = wiki_spans(body)
        .into_iter()
        .filter_map(|span| wiki(&body[span.clone()]).map(|next| (span, next)))
        .collect();
    edits.extend(
        url_spans(body)
            .into_iter()
            .filter_map(|(span, address)| url(path, address).map(|next| (span, next))),
    );
    (!edits.is_empty()).then(|| splice(body, edits))
}

/// What a relative address of a page becomes after a move, when it names a file of the old place.
fn moved_address(
    root: &Path,
    page: &str,
    address: &str,
    moved: &(dyn Fn(&str) -> String + Sync),
) -> Option<String> {
    let end = address.find(['#', '?']).unwrap_or(address.len());
    let (file, rest) = address.split_at(end);
    let scheme = file
        .split('/')
        .next()
        .is_some_and(|part| part.contains(':'));
    if file.is_empty() || file.starts_with('/') || scheme {
        return None;
    }
    let written = decode(file).unwrap_or_else(|| file.to_owned());
    let target = match folder(page) {
        "" => normalize(&written),
        folder => normalize(&format!("{folder}/{written}")),
    };
    let now = moved(page);
    let there = moved(&target);
    // Neither end moved: the address stays as the person wrote it.
    if folder(&now) == folder(page) && there == target {
        return None;
    }
    let next = relative(folder(&now), &there);
    // The move has happened, so what the address meant lies at its new place.
    if next == written || !root.join(&there).exists() {
        return None;
    }
    let next = next
        .replace('%', "%25")
        .replace(' ', "%20")
        .replace('(', "%28")
        .replace(')', "%29")
        .replace('#', "%23")
        .replace('?', "%3F");
    Some(next + rest)
}

impl Space {
    /// Rewrites every page that `wiki` or `url` changes. `moved` gives a page's path now.
    async fn relink(
        &self,
        catalog: &Catalog,
        wiki: &Wiki<'_>,
        url: &Url<'_>,
        moved: &(dyn Fn(&str) -> String + Sync),
        except: Option<&str>,
        signal: &Abort,
    ) -> Result<()> {
        for path in catalog.pages.keys() {
            let text = catalog.documents.get(path);
            if Some(path.as_str()) == except
                || text.is_none_or(|body| rewritten(path, body, wiki, url).is_none())
            {
                continue;
            }
            let next = moved(path);
            let change = |file: &Path, source: &str| {
                let page = file_page(path, file, source)?;
                let body = rewritten(path, &page.body, wiki, url);
                let edits = PageEdits {
                    body: body.as_deref(),
                    ..PageEdits::default()
                };
                write_page(&next, source, page.meta.author, Some(&page.meta), edits)
            };
            self.rewrite(&next, signal, &change).await?;
        }
        Ok(())
    }

    /// Points links, relative addresses and canvas cards at the new places. `catalog` is the space
    /// before the move.
    pub(crate) async fn follow_move(
        &self,
        catalog: &Catalog,
        moved: &(dyn Fn(&str) -> String + Sync),
        signal: &Abort,
    ) -> Result<()> {
        let wiki = |inside: &str| {
            let (path, name) = catalog.resolve(inside)?;
            let next = moved(path);
            (next != path).then(|| format!("{}{}", stem(&next), &inside[name.len()..]))
        };
        let url = |page: &str, address: &str| moved_address(&self.root, page, address, moved);
        self.relink(catalog, &wiki, &url, moved, None, signal)
            .await?;
        let entries = catalog.entries.iter();
        for entry in entries.filter(|entry| entry.kind == AtlasKind::Canvas) {
            let next = moved(&entry.path);
            let change = |source: &str| -> Option<String> {
                let mut canvas = parse_json(source).ok()?;
                let mut changed = false;
                for node in canvas.get_mut("nodes")?.as_array_mut()? {
                    if node.get("type").and_then(Value::as_str) != Some("file") {
                        continue;
                    }
                    let Some(file) = node.get("file").and_then(Value::as_str) else {
                        continue;
                    };
                    let target = catalog.resolve(file).map_or(file, |(path, _)| path);
                    let to = moved(target);
                    if to != target {
                        node["file"] = to.into();
                        changed = true;
                    }
                }
                changed.then(|| stringify_pretty(&canvas))
            };
            // A canvas that cannot be read stays as it is.
            let file = checked_path(&self.root, Some(&next))?;
            if utf8_text(&file)
                .ok()
                .is_none_or(|text| change(&text).is_none())
            {
                continue;
            }
            let kept =
                |_: &Path, source: &str| Ok(change(source).unwrap_or_else(|| source.to_owned()));
            self.rewrite(&next, signal, &kept).await?;
        }
        Ok(())
    }

    /// Follows a new title of the page at `path`; `catalog` is the space with the old one.
    pub(crate) async fn retitled(
        &self,
        catalog: &Catalog,
        path: &str,
        title: &str,
        signal: &Abort,
    ) -> Result<()> {
        let Some(entry) = catalog.entries.iter().find(|entry| entry.path == path) else {
            return Ok(());
        };
        let old = entry.title.as_str();
        if old == title {
            return Ok(());
        }
        // Only the links that named this page by its old title change.
        let wiki = |inside: &str| {
            let (target, name) = catalog.resolve(inside)?;
            (target == path && name.to_lowercase() == old.to_lowercase())
                .then(|| format!("{}{}", stem(path), &inside[name.len()..]))
        };
        let same = |page: &str| page.to_owned();
        self.relink(catalog, &wiki, &|_, _| None, &same, Some(path), signal)
            .await?;
        let milestone = Some(AtlasPageType::Milestone);
        let twice = catalog
            .entries
            .iter()
            .any(|other| other.path != path && other.page_type == milestone && other.title == old);
        if entry.page_type == milestone && !twice {
            self.rename_milestone(catalog, old, title, signal).await?;
        }
        Ok(())
    }

    /// Pages and tasks name their milestone by its title.
    async fn rename_milestone(
        &self,
        catalog: &Catalog,
        old: &str,
        title: &str,
        signal: &Abort,
    ) -> Result<()> {
        for entry in &catalog.entries {
            if entry.kind == AtlasKind::Board {
                // A damaged board reports itself when opened.
                let Ok(board) = self.board(&entry.path, signal).await else {
                    continue;
                };
                for mut card in board.cards {
                    if card.milestone.as_deref() == Some(old) {
                        card.milestone = Some(title.to_owned());
                        let card = CardInput::Whole(Box::new(card));
                        self.card(&entry.path, card, None, signal).await?;
                    }
                }
            } else if entry.milestone.as_deref() == Some(old)
                && catalog.pages.contains_key(&entry.path)
            {
                let path = entry.path.as_str();
                let change = |file: &Path, source: &str| {
                    let meta = file_page(path, file, source)?.meta;
                    let edits = PageEdits {
                        milestone: Some(title),
                        ..PageEdits::default()
                    };
                    write_page(path, source, meta.author, Some(&meta), edits)
                };
                self.rewrite(path, signal, &change).await?;
            }
        }
        Ok(())
    }
}
