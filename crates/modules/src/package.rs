//! The exact files of a module.

use std::fs::{self, Metadata};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::process::{Liveness, liveness};
use fl_base::{Error, Result, hash, json, paths, strings};
use fl_ports::ModuleCopy;
use indexmap::IndexMap;
use sha2::{Digest, Sha256};

use crate::manifest::ModuleManifest;

pub const MANIFEST: &str = ".flecten-module/module.json";
/// Files and folders of one module.
const MAX_ENTRIES: usize = 5000;
/// Bytes of one module.
pub(crate) const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_MANIFEST_BYTES: usize = 128 * 1024;
/// Bytes of an instruction file, the default of `ModulePackage::text`.
pub(crate) const TEXT_BYTES: usize = 64_000;

/// A module as it was reviewed: the bytes of every file, executable code included.
#[derive(Debug, Clone)]
pub struct ModulePackage {
    pub path: PathBuf,
    /// SHA-256 of all names and bytes.
    pub revision: String,
    pub manifest: ModuleManifest,
    /// Contents by path below the module, with `/`.
    pub files: Arc<IndexMap<String, Vec<u8>>>,
}

impl ModulePackage {
    /// A text file of the module, at most `limit` bytes long.
    pub fn text(&self, path: &str, limit: usize) -> Result<&str> {
        let bytes = self.files.get(path).filter(|bytes| bytes.len() <= limit);
        let bytes = bytes.ok_or_else(|| {
            let text = format!("Module resource is missing or exceeds {limit} bytes: {path}");
            Error::invalid(text)
        })?;
        std::str::from_utf8(bytes)
            .map(|text| text.strip_prefix('\u{feff}').unwrap_or(text))
            .map_err(|_| Error::invalid(format!("Module resource is not UTF-8 text: {path}")))
    }

    /// `text` with the limit of instructions, for files that are known to be there.
    pub(crate) fn instruction(&self, path: &str) -> Result<&str> {
        self.text(path, TEXT_BYTES)
    }
}

/// Reads a module. Links and special files are refused, so the revision covers all that can run.
pub fn read_module(path: &Path) -> Result<ModulePackage> {
    let root = paths::resolve(path);
    if !lstat(&root)?.is_dir() {
        return Err(Error::invalid("Module must be a directory"));
    }
    let mut reader = Reader::default();
    reader.walk(&root, "")?;
    let Reader { files, digest, .. } = reader;
    let manifest = files
        .get(MANIFEST)
        .filter(|bytes| bytes.len() <= MAX_MANIFEST_BYTES)
        .ok_or_else(|| Error::invalid(format!("Missing or oversized {MANIFEST}")))?;
    // Editors on Windows put a byte order mark before the JSON.
    let manifest = strings::lossy(manifest.clone());
    let manifest = manifest.strip_prefix('\u{feff}').unwrap_or(&manifest);
    let manifest = ModuleManifest::parse(json::parse(manifest)?)?;
    if let Some(path) = manifest.files().find(|path| !files.contains_key(*path)) {
        return Err(Error::invalid(format!("Missing module resource: {path}")));
    }
    Ok(ModulePackage {
        path: root,
        revision: hash::hex(&digest.finalize()),
        manifest,
        files: Arc::new(files),
    })
}

fn lstat(path: &Path) -> Result<Metadata> {
    path.symlink_metadata()
        .map_err(|error| Error::file("read", path, error))
}

#[derive(Default)]
struct Reader {
    files: IndexMap<String, Vec<u8>>,
    digest: Sha256,
    entries: usize,
    bytes: u64,
}

impl Reader {
    fn walk(&mut self, directory: &Path, relative: &str) -> Result<()> {
        for name in names(directory)? {
            self.entries += 1;
            if self.entries > MAX_ENTRIES {
                return Err(Error::invalid("Module exceeds 5000 entries"));
            }
            let target = directory.join(&name);
            let info = lstat(&target)?;
            let local = match relative {
                "" => name,
                _ => format!("{relative}/{name}"),
            };
            if info.is_dir() {
                self.walk(&target, &local)?;
            } else if info.is_file() {
                self.file(&target, local, &info)?;
            } else {
                let text = "Module resources must be regular files and directories";
                return Err(Error::invalid(text));
            }
        }
        Ok(())
    }

    fn file(&mut self, target: &Path, local: String, info: &Metadata) -> Result<()> {
        self.bytes += info.len();
        if self.bytes > MAX_BYTES {
            let text = "Module exceeds 32 MiB; keep dependencies outside the package";
            return Err(Error::invalid(text));
        }
        let failed = |error| Error::file("read", target, error);
        let file = fl_base::fs::open_regular(target)?;
        let actual = file.metadata().map_err(failed)?;
        let mut content = Vec::with_capacity(info.len() as usize);
        file.take(info.len() + 1)
            .read_to_end(&mut content)
            .map_err(failed)?;
        if !same_file(info, &actual) || content.len() as u64 != info.len() {
            return Err(Error::invalid(
                "Module changed while being read; retry loading",
            ));
        }
        self.digest.update(local.as_bytes());
        self.digest.update([0]);
        self.digest.update(&content);
        self.digest.update([0]);
        self.files.insert(local, content);
        Ok(())
    }
}

/// Names in the order that revisions are computed in: by UTF-16 units.
fn names(directory: &Path) -> Result<Vec<String>> {
    let failed = |error| Error::file("read", directory, error);
    let mut names = fs::read_dir(directory)
        .map_err(failed)?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect::<io::Result<Vec<_>>>()
        .map_err(failed)?;
    names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    Ok(names)
}

#[cfg(unix)]
fn same_file(before: &Metadata, opened: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    before.len() == opened.len() && before.ino() == opened.ino()
}

#[cfg(windows)]
fn same_file(before: &Metadata, opened: &Metadata) -> bool {
    before.len() == opened.len() && before.created().ok() == opened.created().ok()
}

/// The folder of this process below `cwd/.flecten/module-runtime`, for what it works on. What
/// processes that are gone left there is deleted.
// shortcut: a process is known by its id alone, so one in another PID namespace that shares the
// folder counts as gone; lock the folders if containers come to share a project.
pub(crate) fn runtime_dir(cwd: &Path) -> Result<PathBuf> {
    let root = cwd.join(".flecten").join("module-runtime");
    let own = root.join(std::process::id().to_string());
    fs::create_dir_all(&own).map_err(|error| Error::file("create", &own, error))?;
    let entries = fs::read_dir(&root).map_err(|error| Error::file("read", &root, error))?;
    for entry in entries.flatten() {
        let pid = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse().ok());
        if pid.is_none_or(|pid| liveness(pid, None) == Liveness::Dead) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    Ok(own)
}

/// Writes the files of a module below `root`, readable by the user alone.
pub(crate) fn write_files(root: &Path, module: &ModulePackage) -> Result<()> {
    // The manifest goes last: discovery cannot take a package that is only partly copied.
    let (last, others): (Vec<_>, Vec<_>) =
        module.files.iter().partition(|(path, _)| *path == MANIFEST);
    for (path, content) in others.into_iter().chain(last) {
        write_file(root, path, content)?;
    }
    Ok(())
}

pub(crate) fn write_file(root: &Path, path: &str, content: &[u8]) -> Result<()> {
    let target = root.join(path);
    let failed = |error| Error::file("write", &target, error);
    create_private(target.parent().unwrap_or(root), true).map_err(failed)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&target).map_err(failed)?;
    file.write_all(content).map_err(failed)
}

/// A folder only the user can enter.
pub(crate) fn create_private(path: &Path, recursive: bool) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(recursive);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

/// A private copy of a revision, so a change of the source cannot reach a running process. It is
/// deleted with the last handle.
#[derive(Debug, Clone)]
pub struct ModuleFiles(Arc<CopyRoot>);

#[derive(Debug)]
struct CopyRoot(PathBuf);

impl ModuleFiles {
    /// Copies `module` below `cwd/.flecten/module-runtime`.
    pub fn copy(cwd: &Path, module: &ModulePackage) -> Result<Self> {
        let parent = runtime_dir(cwd)?;
        let id = hash::uuid();
        let root = parent.join(format!("{}-{}", module.manifest.name, &id[..8]));
        let failed = |error| Error::file("create", &root, error);
        create_private(&root, false).map_err(failed)?;
        let copy = Self(Arc::new(CopyRoot(root.clone())));
        write_files(&root, module)?;
        Ok(copy)
    }

    pub fn root(&self) -> &Path {
        &self.0.0
    }
}

impl Drop for CopyRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl ModuleCopy for ModuleFiles {
    fn root(&self) -> &Path {
        self.root()
    }

    fn close(&self) -> fl_base::BoxFuture<'static, Result<()>> {
        let root = self.root().to_owned();
        fl_base::task::blocking(
            "delete module copy",
            Box::new(move || match fs::remove_dir_all(&root) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    Err(Error::file("delete", &root, error))
                }
                _ => Ok(()),
            }),
        )
    }
}
