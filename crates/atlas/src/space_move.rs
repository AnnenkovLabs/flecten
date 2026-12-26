//! Moving a document, folder or board, with the subpages and links that follow it.

use std::path::Path;

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_proto_services::atlas::AtlasKind;
use indexmap::IndexMap;

use crate::boards::board_path;
use crate::catalog::page_names;
use crate::files::{
    DocumentKind, checked_path, document_kind, exists, invalid_path, locked, not_found,
    page_companion, rename_pair,
};
use crate::space::Space;

/// Whether two names are one file, as with a change of case on a system that ignores case.
fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let id = |path: &Path| path.symlink_metadata().ok().map(|m| (m.dev(), m.ino()));
        id(a).is_some() && id(a) == id(b)
    }
    #[cfg(not(unix))]
    {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    }
}

impl Space {
    /// Renames within the space and points the `[[links]]` at the new names.
    pub fn move_to<'a>(
        &'a self,
        from: &'a str,
        to: &'a str,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let target = checked_path(&self.root, Some(to))?;
            let source = checked_path(&self.root, Some(from))?;
            let catalog = self.catalog(signal).await?;
            let entry = catalog.entries.iter().find(|item| item.path == from);
            let entry = entry.ok_or_else(not_found)?;
            if entry.kind == AtlasKind::Board {
                board_path(to)?;
            }
            let document = match entry.kind {
                AtlasKind::Page => Some(DocumentKind::Page),
                AtlasKind::Canvas => Some(DocumentKind::Canvas),
                _ => None,
            };
            if let Some(kind) = document
                && document_kind(to)? != kind
            {
                return Err(invalid_path());
            }
            let companion = match entry.kind {
                AtlasKind::Page => page_companion(&self.root, from)?,
                _ => None,
            };
            let nested = match entry.kind {
                AtlasKind::Folder => Some(from),
                _ => companion.as_deref(),
            };
            if nested.is_some_and(|nested| to.starts_with(&format!("{nested}/"))) {
                return Err(invalid_path());
            }
            let folders = companion.clone().map(|old| {
                let new = to.strip_suffix(".md").unwrap_or(to).to_owned();
                (old, new)
            });
            let pair = match &folders {
                Some((old, new)) => Some((
                    checked_path(&self.root, Some(old))?,
                    checked_path(&self.root, Some(new))?,
                )),
                None => None,
            };
            let below = |path: &str, folder: &str| {
                path.strip_prefix(folder)
                    .filter(|rest| rest.starts_with('/'))
                    .map(str::to_owned)
            };
            let moved = |path: &str| {
                if path == from {
                    return to.to_owned();
                }
                if let Some(rest) = below(path, from) {
                    return format!("{to}{rest}");
                }
                if let Some((old, new)) = &folders
                    && let Some(rest) = below(path, old)
                {
                    return format!("{new}{rest}");
                }
                path.to_owned()
            };
            let mut rewrites = IndexMap::new();
            for page in &catalog.entries {
                let next = moved(&page.path);
                if page.kind != AtlasKind::Page || next == page.path {
                    continue;
                }
                let stem = next.strip_suffix(".md").unwrap_or(&next);
                for name in page_names(page) {
                    rewrites.insert(format!("[[{name}]]"), format!("[[{stem}]]"));
                }
            }
            let occupied = || {
                let taken = |a: &Path, b: &Path| b.exists() && !same_file(a, b);
                taken(&source, &target) || pair.as_ref().is_some_and(|(a, b)| taken(a, b))
            };
            {
                let _source = locked(&source, &self.locks, signal).await?;
                if occupied() {
                    return Err(exists());
                }
                // A change of case is one file, whose lock is already held.
                let _target = match same_file(&source, &target) {
                    true => None,
                    false => Some(locked(&target, &self.locks, signal).await?),
                };
                if occupied() {
                    return Err(exists());
                }
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|error| Error::file("create", parent, error))?;
                }
                rename_pair(&source, &target, pair.as_ref())?;
                self.changed(from);
                self.changed(to);
                if let Some((old, new)) = &folders {
                    self.changed(old);
                    self.changed(new);
                }
            }
            self.relink(&catalog, &rewrites, &moved, None, signal).await
        })
    }
}
