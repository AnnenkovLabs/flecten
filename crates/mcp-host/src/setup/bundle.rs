//! Unpacks `.mcpb` and `.dxt` files.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use fl_base::hash::sha256_hex;
use fl_base::paths::resolve;
use fl_base::{Error, Result, task};
use fl_mcp::mcp_saved_icon;
use fl_proto::mcp::McpDraft;

use super::draft::draft_id;
use super::manifest::Manifest;
use super::source::installed;
use super::zip::{Zip, ZipEntry, bad, read_zip};

const MAX_FILE: u64 = 200 * 1024 * 1024;

fn write_entries(zip: &mut Zip<'_>, entries: &[ZipEntry], root: &Path) -> Result<()> {
    for entry in entries {
        let path = root.join(&entry.name);
        let folder = if entry.directory {
            Some(path.as_path())
        } else {
            path.parent()
        };
        if let Some(folder) = folder {
            std::fs::create_dir_all(folder).map_err(|e| Error::file("create", folder, e))?;
        }
        if entry.directory {
            continue;
        }
        let data = zip.read(entry)?;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(
            &mut options,
            if entry.executable { 0o755 } else { 0o644 },
        );
        let written = options
            .open(&path)
            .and_then(|mut file| file.write_all(&data));
        written.map_err(|e| Error::file("write", &path, e))?;
    }
    Ok(())
}

fn extract(zip: &mut Zip<'_>, entries: &[ZipEntry], folder: &Path) -> Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = folder.parent() {
        std::fs::create_dir_all(parent).map_err(|e| Error::file("create", parent, e))?;
    }
    let mut temporary = folder.as_os_str().to_owned();
    let turn = NEXT.fetch_add(1, Ordering::Relaxed);
    temporary.push(format!(".tmp-{}-{turn}", std::process::id()));
    let temporary = PathBuf::from(temporary);
    std::fs::create_dir(&temporary).map_err(|e| Error::file("create", &temporary, e))?;
    let done = write_entries(zip, entries, &temporary).and_then(|()| {
        match std::fs::rename(&temporary, folder) {
            // Another call unpacked the same file first.
            Err(error) if !folder.exists() => Err(Error::file("rename", folder, error)),
            _ => Ok(()),
        }
    });
    // Gone already after a successful rename.
    let _ = std::fs::remove_dir_all(&temporary);
    done
}

fn open(path: &Path, target: &Path) -> Result<McpDraft> {
    let info = std::fs::metadata(path).map_err(|e| Error::file("read", path, e))?;
    if !info.is_file() || info.len() > MAX_FILE {
        return Err(bad("not a file of at most 200 MB"));
    }
    let data = fl_base::fs::read_bounded(path, MAX_FILE)?;
    let (mut zip, entries) = read_zip(&data)?;
    let listing = entries.iter().find(|entry| entry.name == "manifest.json");
    let listing = listing.ok_or_else(|| bad("no manifest.json"))?;
    let manifest = Manifest::parse(&zip.read(listing)?)?;
    if !manifest.supports_this_system() {
        return Err(Error::invalid(
            "This extension does not support this operating system",
        ));
    }
    let hash = sha256_hex(&data);
    let name = draft_id(&manifest.name, &Default::default());
    let folder = resolve(target).join(format!("{name}-{}", &hash[..12]));
    if !folder.exists() {
        extract(&mut zip, &entries, &folder)?;
    }
    manifest.draft(&folder, &installed)
}

/// Unpacks an `.mcpb` or `.dxt` file under `target` and returns the server it brings.
pub async fn open_bundle(path: &Path, target: &Path) -> Result<McpDraft> {
    let (path, target) = (path.to_owned(), target.to_owned());
    let work = Box::new(move || open(&path, &target));
    let mut draft = task::blocking("mcp-bundle", work).await?;
    if let Some(source) = &draft.icon_source {
        draft.icon = mcp_saved_icon(source).await;
    }
    Ok(draft)
}
