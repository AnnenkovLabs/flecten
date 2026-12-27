//! Paths inside a space: what may be named, where it lands on disk and who holds it.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use fl_base::fs::{FileLock, WalkEntry, read_dir_sorted, rename_with_retry};
use fl_base::json::JsonObject;
use fl_base::{Abort, Error, Result, hash, paths, utf16};
use fl_ports::{refusal_of, refusal_with};
use serde_json::Value;

/// Why Atlas refused a request; the window translates the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtlasCode {
    InvalidPath,
    Conflict,
    Exists,
    NotFound,
}

impl AtlasCode {
    /// The wire spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidPath => "invalid_path",
            Self::Conflict => "conflict",
            Self::Exists => "exists",
            Self::NotFound => "not_found",
        }
    }
}

/// An error whose response carries the code; `current` is the revision that is on disk.
pub fn atlas_error(code: AtlasCode, current: Option<Option<&str>>) -> Error {
    let mut fields = JsonObject::new();
    if let Some(current) = current {
        fields.insert("revision".into(), current.map_or(Value::Null, Value::from));
    }
    refusal_with(code.as_str(), code.as_str(), fields)
}

/// The Atlas code of an error, if it is a refusal.
pub fn atlas_code(error: &Error) -> Option<&str> {
    refusal_of(error).map(|refusal| refusal.code.as_str())
}

pub(crate) fn invalid_path() -> Error {
    atlas_error(AtlasCode::InvalidPath, None)
}

pub(crate) fn not_found() -> Error {
    atlas_error(AtlasCode::NotFound, None)
}

pub(crate) fn exists() -> Error {
    atlas_error(AtlasCode::Exists, None)
}

/// The revision of a text: SHA-256 in lowercase hex.
pub fn revision(text: &str) -> String {
    hash::sha256_hex(text.as_bytes())
}

/// One name of a path: not empty, not hidden, without separators.
pub fn segment(name: &str) -> Result<&str> {
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\', '\0']) {
        return Err(invalid_path());
    }
    Ok(name)
}

fn has_drive(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() > 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'/'
}

/// A relative path with `/` between its parts, at most 400 units.
pub fn valid_path(path: &str) -> Result<&str> {
    if path.is_empty() || utf16::len(path) > 400 || has_drive(path) {
        return Err(invalid_path());
    }
    for part in path.split('/') {
        segment(part)?;
    }
    Ok(path)
}

pub(crate) fn root_path(parent: &Path, name: &str) -> Result<PathBuf> {
    Ok(paths::canonical_path(parent)?.join(name))
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

/// `path` below `root`, refusing a root that is a link and links that leave the space.
pub fn checked_path(root: &Path, path: Option<&str>) -> Result<PathBuf> {
    let parts = match path {
        Some(path) => Some(valid_path(path)?.split('/')),
        None => None,
    };
    if is_link(root) {
        return Err(invalid_path());
    }
    let mut file = root.to_owned();
    for part in parts.into_iter().flatten() {
        file.push(part);
        if !is_link(&file) {
            continue;
        }
        let target = paths::canonical_existing_path(&file).map_err(|_| invalid_path())?;
        let inside = paths::relative_posix(root, &target).ok_or_else(invalid_path)?;
        if inside.is_empty() || inside.split('/').any(|name| name.starts_with('.')) {
            return Err(invalid_path());
        }
    }
    Ok(file)
}

/// What a document path holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentKind {
    Page,
    Canvas,
}

/// The kind of a document path; cards and other files are not documents.
pub fn document_kind(path: &str) -> Result<DocumentKind> {
    let mut parts = valid_path(path)?.split('/');
    if parts.next() == Some("boards") && parts.nth(1) == Some("cards") {
        return Err(invalid_path());
    }
    if path.ends_with(".md") {
        Ok(DocumentKind::Page)
    } else if path.ends_with(".canvas") {
        Ok(DocumentKind::Canvas)
    } else {
        Err(invalid_path())
    }
}

/// The folder of subpages beside a page, when there is one.
pub(crate) fn page_companion(root: &Path, path: &str) -> Result<Option<String>> {
    let Some(companion) = path.strip_suffix(".md") else {
        return Ok(None);
    };
    let target = checked_path(root, Some(companion))?;
    let folder = fs::symlink_metadata(target).is_ok_and(|meta| meta.is_dir());
    Ok(folder.then(|| companion.to_owned()))
}

/// Moves a file and its folder of subpages together.
pub(crate) fn rename_pair(
    source: &Path,
    target: &Path,
    companion: Option<&(PathBuf, PathBuf)>,
) -> Result<()> {
    move_path(source, target)?;
    let Some((from, to)) = companion else {
        return Ok(());
    };
    move_path(from, to).inspect_err(|_| {
        // Undone as far as it can be; the first failure is the one to report.
        let _ = move_path(target, source);
    })
}

/// A rename cannot cross disks, and the trash of a project may sit on another one.
fn move_path(source: &Path, target: &Path) -> Result<()> {
    rename_with_retry(source, target).or_else(|error| {
        let crosses = error
            .io_error()
            .is_some_and(|io| io.kind() == ErrorKind::CrossesDevices);
        if !crosses {
            return Err(error);
        }
        copy_across(source, target)
    })
}

/// Copies first and removes after, so a failure leaves the source whole.
fn copy_across(source: &Path, target: &Path) -> Result<()> {
    let failed = |action, path: &Path, error| Error::file(action, path, error);
    let folder = fs::symlink_metadata(source)
        .map_err(|error| failed("read", source, error))?
        .is_dir();
    copy_tree(source, target)
        .inspect_err(|_| {
            let _ = match folder {
                true => fs::remove_dir_all(target),
                false => fs::remove_file(target),
            };
        })
        .map_err(|error| failed("replace", target, error))?;
    match folder {
        true => fs::remove_dir_all(source),
        false => fs::remove_file(source),
    }
    .map_err(|error| failed("remove", source, error))
}

fn copy_tree(source: &Path, target: &Path) -> std::io::Result<()> {
    let kind = fs::symlink_metadata(source)?.file_type();
    #[cfg(unix)]
    if kind.is_symlink() {
        return std::os::unix::fs::symlink(fs::read_link(source)?, target);
    }
    if !kind.is_dir() {
        return fs::copy(source, target).map(drop);
    }
    fs::create_dir(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        copy_tree(&entry.path(), &target.join(entry.file_name()))?;
    }
    Ok(())
}

/// Text that is about to be edited: read any other way, the save would replace its characters.
fn utf8(path: &Path, bytes: Vec<u8>) -> Result<String> {
    String::from_utf8(bytes).map_err(|_| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        Error::invalid(format!(
            "{name} is not UTF-8 text. Save it as UTF-8 to edit it here."
        ))
    })
}

/// The text of a file, or nothing when it is absent.
pub(crate) fn optional_text(path: &Path) -> Result<Option<String>> {
    match fs::read(path) {
        Ok(bytes) => utf8(path, bytes).map(Some),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Error::file("read", path, error)),
    }
}

fn lossy(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
}

pub(crate) fn utf8_text(path: &Path) -> Result<String> {
    let bytes = fs::read(path).map_err(|error| Error::file("read", path, error))?;
    utf8(path, bytes)
}

/// The text as far as it reads, for what only looks at it.
pub(crate) fn text(path: &Path) -> Result<String> {
    fs::read(path)
        .map(lossy)
        .map_err(|error| Error::file("read", path, error))
}

/// The visible entries of a folder in name order; an absent folder is empty.
pub(crate) fn children(path: &Path) -> Result<Vec<WalkEntry>> {
    match read_dir_sorted(path) {
        Ok(mut entries) => {
            entries.retain(|entry| !entry.name.starts_with('.'));
            Ok(entries)
        }
        Err(error)
            if error
                .io_error()
                .is_some_and(|io| io.kind() == ErrorKind::NotFound) =>
        {
            Ok(Vec::new())
        }
        Err(error) => Err(error),
    }
}

/// Holds one file against other writers. The lock lies outside the tree, so a refused write
/// creates no Atlas.
pub(crate) async fn locked(file: &Path, locks: &Path, signal: &Abort) -> Result<FileLock> {
    let key = revision(&paths::canonical_path(file)?.to_string_lossy());
    FileLock::acquire(&locks.join(format!(".atlas-{key}.lock")), signal).await
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_folder_that_cannot_be_renamed_is_copied_whole() {
        let dir = fl_base::testing::temp_dir();
        let (from, to) = (dir.join("a"), dir.join("b"));
        std::fs::create_dir_all(from.join("sub")).unwrap();
        std::fs::write(from.join("sub/page.md"), "text").unwrap();
        super::copy_across(&from, &to).unwrap();
        assert!(!from.exists());
        assert_eq!(
            std::fs::read_to_string(to.join("sub/page.md")).unwrap(),
            "text"
        );
    }
}
