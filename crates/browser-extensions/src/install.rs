//! Gets the two browsers: what the machine has, what was fetched before, else a download.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Error, Result, codes, hash};
use serde::Deserialize;

use crate::builds::{CAMOUFOX_VERSION, CamoufoxBuild, camoufox_build};
use crate::http::{Fetch, HttpFetch};
use crate::links::entry_path;
use crate::remote_zip::{ZipIndex, extract_zip, read_zip_index};
use crate::zip::ZipEntry;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallProgress {
    pub name: &'static str,
    pub received: u64,
    pub total: u64,
}

pub type OnProgress = Arc<dyn Fn(InstallProgress) + Send + Sync>;

const VERSIONS_URL: &str = "https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions-with-downloads.json";

/// The name of the platform in Chrome for Testing's list, and the program inside its archive.
fn chrome_platform(os: &str, arch: &str) -> Option<(&'static str, String)> {
    Some(match (os, arch) {
        ("macos", _) => {
            let name = if arch == "aarch64" {
                "mac-arm64"
            } else {
                "mac-x64"
            };
            let app = "Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing";
            (name, format!("chrome-{name}/{app}"))
        }
        ("windows", _) => ("win64", "chrome-win64/chrome.exe".into()),
        (_, "x86_64") => ("linux64", "chrome-linux64/chrome".into()),
        _ => return None,
    })
}

#[derive(Deserialize)]
struct Versions {
    channels: Channels,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Channels {
    stable: Stable,
}

#[derive(Deserialize)]
struct Stable {
    version: String,
    downloads: Downloads,
}

#[derive(Deserialize)]
struct Downloads {
    chrome: Vec<Download>,
}

#[derive(Deserialize)]
struct Download {
    platform: String,
    url: String,
}

/// The newest stable version and the address of its archive for `platform`.
pub fn parse_chrome_versions(text: &str, platform: &str) -> Result<(String, String)> {
    let stable = fl_base::json::from_str::<Versions>(text)?.channels.stable;
    // It names a folder, so only digits and dots.
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    if stable.version.len() > 40 || !stable.version.split('.').all(digits) {
        return Err(Error::invalid("Chrome versions: an unusable version."));
    }
    let found = stable
        .downloads
        .chrome
        .into_iter()
        .find(|entry| entry.platform == platform)
        .ok_or_else(|| Error::invalid(format!("Chrome for Testing has no {platform} build.")))?;
    Ok((stable.version, found.url))
}

/// Unpacks into a staging folder first, so a broken download leaves no half browser behind.
async fn staged(
    index: &ZipIndex,
    target: &Path,
    wanted: Option<&(dyn Fn(&ZipEntry) -> bool + Sync)>,
    empty: Option<&str>,
    signal: &Abort,
    name: &'static str,
    progress: OnProgress,
) -> Result<()> {
    let staging = PathBuf::from(format!("{}.part-{}", target.display(), &hash::uuid()[..8]));
    let failed = |path: &Path, error| Error::file("install", path, error);
    let filled = async {
        fs::create_dir_all(&staging).map_err(|error| failed(&staging, error))?;
        let report = Arc::new(move |received, total| {
            progress(InstallProgress {
                name,
                received,
                total,
            })
        });
        extract_zip(index, &staging, wanted, signal, report).await?;
        if let Some(folder) = empty {
            let path = entry_path(&staging, folder)?;
            fs::create_dir_all(&path).map_err(|error| failed(&path, error))?;
        }
        if target.exists() {
            fs::remove_dir_all(target).map_err(|error| failed(target, error))?;
        }
        fl_base::fs::rename_with_retry(&staging, target)
    }
    .await;
    let _ = fs::remove_dir_all(&staging);
    filled
}

/// `dir` holds the downloaded browsers.
#[derive(Debug, Clone)]
pub struct Installer {
    pub dir: PathBuf,
    /// Where the list of Chrome versions is.
    pub versions_url: String,
}

impl Installer {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            versions_url: VERSIONS_URL.into(),
        }
    }

    /// The Camoufox program: `FLECTEN_CAMOUFOX_PATH`, an earlier download, or a new one.
    pub fn camoufox(
        &self,
        signal: &Abort,
        progress: OnProgress,
    ) -> BoxFuture<'static, Result<PathBuf>> {
        let given = std::env::var("FLECTEN_CAMOUFOX_PATH").unwrap_or_default();
        if !given.trim().is_empty() {
            let path = PathBuf::from(given.trim());
            return Box::pin(async move { Ok(path) });
        }
        let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
        match camoufox_build(os, arch) {
            Some(build) => self.camoufox_release(build, signal, progress),
            None => {
                let message = format!("Camoufox has no build for {os} {arch}.");
                Box::pin(async move { Err(Error::invalid(message)) })
            }
        }
    }

    /// Downloads `build` unless it is there, and checks that it is the pinned one.
    pub fn camoufox_release(
        &self,
        build: CamoufoxBuild,
        signal: &Abort,
        progress: OnProgress,
    ) -> BoxFuture<'static, Result<PathBuf>> {
        let root = self.dir.join("camoufox").join(CAMOUFOX_VERSION);
        let signal = signal.clone();
        Box::pin(async move {
            let binary = root.join(build.binary);
            if binary.exists() {
                return Ok(binary);
            }
            let index = read_zip_index(&build.url, &signal).await?;
            if index.size != build.size || index.sha256 != build.sha256 {
                return Err(Error::invalid(
                    "The Camoufox release does not match the pinned build.",
                ));
            }
            // The bundled fonts are most of the archive; without them it looks like this computer.
            let fonts = format!("{}/", build.fonts);
            let wanted = |entry: &ZipEntry| !entry.name.starts_with(&fonts);
            staged(
                &index,
                &root,
                Some(&wanted),
                Some(build.fonts),
                &signal,
                "Camoufox",
                progress,
            )
            .await?;
            Ok(binary)
        })
    }

    /// The Chrome or Chromium of the machine, an earlier download, or Chrome for Testing.
    pub fn chrome(
        &self,
        signal: &Abort,
        progress: OnProgress,
    ) -> BoxFuture<'static, Result<PathBuf>> {
        match fl_browser_vault::installed_browser() {
            Some(found) => Box::pin(async move { Ok(found) }),
            None => self.chrome_download(signal, progress),
        }
    }

    /// `chrome` without looking at the machine.
    pub fn chrome_download(
        &self,
        signal: &Abort,
        progress: OnProgress,
    ) -> BoxFuture<'static, Result<PathBuf>> {
        let root = self.dir.join("chrome");
        let list = self.versions_url.clone();
        let signal = signal.clone();
        Box::pin(async move {
            let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
            let (platform, binary) = chrome_platform(os, arch).ok_or_else(|| {
                Error::invalid(
                    "No Chrome or Chromium found. Install Chromium with the system packages.",
                )
            })?;
            for entry in fs::read_dir(&root).into_iter().flatten().flatten() {
                let found = entry.path().join(&binary);
                if !entry.file_name().to_string_lossy().contains(".part-") && found.exists() {
                    return Ok(found);
                }
            }
            let limit = signal.with_timeout(std::time::Duration::from_secs(30));
            let answer = HttpFetch.get(list, limit).await.map_err(|error| {
                Error::new(codes::IO, format!("Chrome versions: {}", error.message))
            })?;
            let (version, url) =
                parse_chrome_versions(&String::from_utf8_lossy(&answer), platform)?;
            let index = read_zip_index(&url, &signal).await?;
            let target = root.join(&version);
            staged(&index, &target, None, None, &signal, "Chrome", progress).await?;
            Ok(target.join(binary))
        })
    }
}
