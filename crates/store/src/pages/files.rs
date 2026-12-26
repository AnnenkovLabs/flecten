//! The files of an archive. A link never leads out of the folder of its session.

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use fl_base::fs::{create_dir_durable, write_atomic_sync};
use fl_base::paths::{SessionPaths, canonical_existing_path};
use fl_base::{Error, Result, codes};
use fl_events::page_command::PageKind;

/// A page larger than this is not text a model wrote.
const MAX_PAGE: u64 = 1024 * 1024 * 1024;

/// The folder of the pages, refused when a link moved it elsewhere.
pub(super) fn directory(paths: &SessionPaths) -> Result<PathBuf> {
    let root = canonical_existing_path(&paths.root)?;
    let actual = canonical_existing_path(&paths.pages)?;
    let expected = paths
        .pages
        .strip_prefix(&paths.root)
        .map(|inner| root.join(inner));
    if actual == expected.unwrap_or_else(|_| paths.pages.clone()) {
        return Ok(actual);
    }
    Err(Error::invalid(
        "Page archive must remain inside its original session directory",
    ))
}

pub(super) fn archive_file(paths: &SessionPaths, page: u64, kind: PageKind) -> Result<PathBuf> {
    let path = directory(paths)?.join(match kind {
        PageKind::Summary => format!("{page}.md"),
        PageKind::Transcript => format!("{page}.transcript.md"),
    });
    let info = fs::symlink_metadata(&path).map_err(|error| Error::file("read", &path, error))?;
    if info.is_file() {
        return Ok(path);
    }
    Err(Error::invalid("Page archive entries must be regular files"))
}

/// The number in `<n>.md`.
fn page_number(name: &str) -> Option<u64> {
    let digits = name.strip_suffix(".md")?;
    let page: u64 = digits.parse().ok()?;
    (page > 0 && page.to_string() == digits).then_some(page)
}

/// The pages on disk in order.
pub(super) fn page_numbers(paths: &SessionPaths) -> Result<Vec<u64>> {
    let directory = match directory(paths) {
        Ok(directory) => directory,
        Err(error) if error.code == codes::NOT_FOUND => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let fail = |error| Error::file("read", &directory, error);
    let mut pages = Vec::new();
    for entry in fs::read_dir(&directory).map_err(fail)? {
        let entry = entry.map_err(fail)?;
        if let Some(page) = entry.file_name().to_str().and_then(page_number)
            && entry.file_type().is_ok_and(|kind| kind.is_file())
        {
            pages.push(page);
        }
    }
    pages.sort_unstable();
    Ok(pages)
}

/// Calls `visit` for every line until it gives false.
pub(super) fn text_lines(path: &Path, visit: &mut dyn FnMut(&str) -> bool) -> Result<()> {
    let fail = |error| Error::file("read", path, error);
    for line in BufReader::new(File::open(path).map_err(fail)?).split(b'\n') {
        let line = fl_base::strings::lossy(line.map_err(fail)?);
        if !visit(line.strip_suffix('\r').unwrap_or(&line)) {
            break;
        }
    }
    Ok(())
}

/// Copies the pages up to `last_page`, the ones committed before the point a copy starts from.
pub(crate) fn copy_page_archive(
    source: &SessionPaths,
    target: &SessionPaths,
    last_page: u64,
) -> Result<()> {
    let mut pages = page_numbers(source)?;
    pages.retain(|page| *page <= last_page);
    if pages.is_empty() {
        return Ok(());
    }
    create_dir_durable(&target.pages, None)?;
    let root = directory(target)?;
    for page in pages {
        // The summary goes last, because it commits the page.
        for kind in [PageKind::Transcript, PageKind::Summary] {
            let path = match archive_file(source, page, kind) {
                Ok(path) => path,
                Err(error) if kind == PageKind::Transcript && error.code == codes::NOT_FOUND => {
                    continue;
                }
                Err(error) => return Err(error),
            };
            let bytes = fl_base::fs::read_bounded(&path, MAX_PAGE)?;
            let name = path.file_name().unwrap_or_default();
            write_atomic_sync(&root.join(name), &bytes, Some(0o600))?;
        }
    }
    Ok(())
}
