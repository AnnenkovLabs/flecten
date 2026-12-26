//! Puts a source's files into an empty folder, ready to be loaded, and says what they are.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::{Abort, Error, Result, hash};
use fl_proto_services::browser_extensions::{BrowserMode, ExtensionSource};

use crate::adapt::write_manifest;
use crate::archive::unpack_archive;
use crate::crx::read_crx;
use crate::http::Fetch;
use crate::manifest::Manifest;
use crate::sources::{Source, chrome_crx, firefox_xpi};

/// A link back to a folder above would be copied without end. macOS follows at most 32 links itself.
const MAX_DEPTH: usize = 30;

pub(crate) struct Unpacked {
    pub id: String,
    pub mode: BrowserMode,
    pub source: ExtensionSource,
    pub from: String,
}

/// Changes only Chrome needs: the developer's key keeps the store's id, and `split` lets the
/// extension's pages open in the chat's separate (incognito-like) browser context.
fn adapt_for_chrome(folder: &Path, public_key: Option<&[u8]>) -> Result<()> {
    let mut manifest = Manifest::read(folder)?.raw();
    if let Some(key) = public_key {
        manifest.insert("key".into(), STANDARD.encode(key).into());
    }
    manifest.insert("incognito".into(), "split".into());
    write_manifest(folder, manifest)
}

/// Copies a folder of the person, links followed, without its `.git`.
pub(crate) fn copy_folder(from: &Path, to: &Path, depth: usize) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(Error::invalid("The folder is nested too deeply."));
    }
    let failed = |path: &Path, error| Error::file("copy", path, error);
    fs::create_dir_all(to).map_err(|error| failed(to, error))?;
    for entry in fs::read_dir(from).map_err(|error| failed(from, error))? {
        let entry = entry.map_err(|error| failed(from, error))?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        if entry.file_name() == ".git" {
            continue;
        }
        let kind = fs::metadata(&source).map_err(|error| failed(&source, error))?;
        if kind.is_dir() {
            copy_folder(&source, &target, depth + 1)?;
        } else if kind.is_file() {
            fs::copy(&source, &target).map_err(|error| failed(&source, error))?;
        }
    }
    Ok(())
}

pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| Error::internal(error.to_string()))?
}

fn from_chrome(id: String, file: &[u8], folder: &Path) -> Result<Unpacked> {
    let crx = read_crx(file)?;
    if crx.id != id {
        return Err(Error::invalid(format!(
            "The store sent another extension ({}) than the one asked for.",
            crx.id
        )));
    }
    // Chrome refuses to load an unpacked folder that holds the store's own `_metadata`.
    unpack_archive(crx.zip, folder, &|name| name.starts_with("_metadata/"))?;
    adapt_for_chrome(folder, Some(crx.public_key))?;
    Ok(Unpacked {
        from: format!("https://chromewebstore.google.com/detail/{id}"),
        id,
        mode: BrowserMode::Devtools,
        source: ExtensionSource::ChromeWebStore,
    })
}

fn from_folder(path: PathBuf, folder: &Path) -> Result<Unpacked> {
    let shown = path.to_string_lossy().into_owned();
    if !path.is_dir() {
        return Err(Error::invalid(format!("{shown} is not a folder.")));
    }
    let manifest = Manifest::read(&path)?;
    let mode = manifest.folder_mode();
    copy_folder(&path, folder, 0)?;
    if mode == BrowserMode::Devtools {
        adapt_for_chrome(folder, None)?;
    }
    let gecko = manifest.gecko_id().filter(|_| mode == BrowserMode::Browse);
    let id = gecko.map_or_else(
        || format!("folder-{}", &hash::sha256_hex(shown.as_bytes())[..16]),
        str::to_owned,
    );
    Ok(Unpacked {
        id,
        mode,
        source: ExtensionSource::Folder,
        from: shown,
    })
}

pub(crate) async fn unpack(
    source: Source,
    folder: PathBuf,
    signal: &Abort,
    get: &Arc<dyn Fetch>,
) -> Result<Unpacked> {
    match source {
        Source::ChromeWebStore { id } => {
            let file = chrome_crx(&id, signal, get.as_ref()).await?;
            blocking(move || from_chrome(id, &file, &folder)).await
        }
        Source::FirefoxAddOns { slug } => {
            let (id, bytes) = firefox_xpi(&slug, signal, get.as_ref()).await?;
            blocking(move || {
                unpack_archive(&bytes, &folder, &|_| false)?;
                Manifest::read(&folder)?;
                Ok(Unpacked {
                    id,
                    mode: BrowserMode::Browse,
                    source: ExtensionSource::FirefoxAddOns,
                    from: format!("https://addons.mozilla.org/firefox/addon/{slug}/"),
                })
            })
            .await
        }
        Source::Folder { path } => blocking(move || from_folder(path, &folder)).await,
    }
}
