//! The `cloudflared` binary: the installed one, or a pinned download verified by its hash.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use fl_base::{Abort, Error, Result, abortable, env, hash};
use tokio::process::Command;

use crate::http::download_client;

pub(crate) const CLOUDFLARED_VERSION: &str = "2026.12.2";
const RELEASES: &str = "https://github.com/cloudflare/cloudflared/releases/download";
const DOWNLOAD: Duration = Duration::from_secs(120);

/// The asset of one platform.
#[derive(Debug, Clone)]
pub(crate) struct Pin {
    pub asset: String,
    pub sha256: String,
    pub archive: bool,
}

/// Where to download from and what each platform gets.
pub(crate) struct Source {
    pub base: String,
    pub pins: HashMap<&'static str, Pin>,
}

impl Default for Source {
    fn default() -> Self {
        let pin = |key: &'static str, asset: &str, sha256: &str| {
            let pin = Pin {
                asset: asset.to_owned(),
                sha256: sha256.to_owned(),
                archive: asset.ends_with(".tgz"),
            };
            (key, pin)
        };
        Self {
            base: RELEASES.to_owned(),
            pins: HashMap::from([
                pin(
                    "linux-x64",
                    "cloudflared-linux-amd64",
                    "758796d8fdea3c095a6899865e50a7a80b99d12d63a6e0e881ac14dcb1da51c2",
                ),
                pin(
                    "linux-arm64",
                    "cloudflared-linux-arm64",
                    "4dcab96c353485a9b7f3919c2762f2875560553469460c821a696b6f16e2d947",
                ),
                pin(
                    "linux-arm",
                    "cloudflared-linux-arm",
                    "e175a36a85d351d0eb2078bd1f7b7b1ce65330644ab85ce30849244f4eb60010",
                ),
                pin(
                    "darwin-x64",
                    "cloudflared-darwin-amd64.tgz",
                    "f64432dc7b116f78f70853900cc2bb2fd8bc2d9b38acd704b23dcdce2cacfa97",
                ),
                pin(
                    "darwin-arm64",
                    "cloudflared-darwin-arm64.tgz",
                    "9a01239dc2fbdb1af4b7ea7230db612069ae2e6a2ca4466ee70e18b04b7156e3",
                ),
                pin(
                    "win32-x64",
                    "cloudflared-windows-amd64.exe",
                    "6957105acaf646bd45a85f651057bde93738a7124dc41d6324f8abfe530a7264",
                ),
            ]),
        }
    }
}

/// The name of this platform in the pins.
pub(crate) fn platform() -> String {
    let system = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    format!("{system}-{arch}")
}

async fn unpack(archive: &Path, into: &Path) -> Result<()> {
    let status = Command::new("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(into)
        .arg("cloudflared")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .status()
        .await?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::internal("cannot unpack cloudflared"))
    }
}

async fn install(url: String, pin: Pin, staging: &Path, path: &Path) -> Result<()> {
    let failed = |_| Error::internal("cloudflared download failed");
    let response = download_client()?.get(url).send().await.map_err(failed)?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        return Err(Error::internal(format!(
            "cloudflared download failed ({status})"
        )));
    }
    let bytes = response.bytes().await.map_err(failed)?;
    if hash::sha256_hex(&bytes) != pin.sha256 {
        return Err(Error::internal("cloudflared SHA-256 mismatch"));
    }
    let download = staging.join(&pin.asset);
    tokio::fs::write(&download, &bytes).await?;
    let binary = if pin.archive {
        unpack(&download, staging).await?;
        staging.join("cloudflared")
    } else {
        download
    };
    #[cfg(unix)]
    tokio::fs::set_permissions(&binary, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .await?;
    tokio::fs::rename(&binary, path).await?;
    Ok(())
}

/// Removes the versions that were downloaded before.
async fn prune(folder: &Path, keep: &str) -> Result<()> {
    let mut entries = tokio::fs::read_dir(folder).await?;
    while let Some(entry) = entries.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type().await?.is_file() && name != keep && name.starts_with("cloudflared-") {
            tokio::fs::remove_file(entry.path()).await?;
        }
    }
    Ok(())
}

/// The binary to run, `None` when there is none for this platform. An installed one wins.
pub(crate) async fn resolve_cloudflared(
    profile: &Path,
    signal: &Abort,
    source: &Source,
    installed: Option<PathBuf>,
) -> Result<Option<PathBuf>> {
    if let Some(installed) = installed.or_else(|| env::which("cloudflared")) {
        return Ok(Some(installed));
    }
    let folder = profile.join("remote").join("bin");
    let suffix = if cfg!(windows) { ".exe" } else { "" };
    let name = format!("cloudflared-{CLOUDFLARED_VERSION}{suffix}");
    let path = folder.join(&name);
    if path.exists() {
        return Ok(Some(path));
    }
    let Some(pin) = source.pins.get(platform().as_str()).cloned() else {
        return Ok(None);
    };
    tokio::fs::create_dir_all(&folder).await?;
    let staging = folder.join(format!(".download-{}", hash::uuid()));
    tokio::fs::create_dir(&staging).await?;
    let url = format!("{}/{CLOUDFLARED_VERSION}/{}", source.base, pin.asset);
    let (at, to) = (staging.clone(), path.clone());
    let work = Box::pin(async move { install(url, pin, &at, &to).await });
    let installed = abortable(work, &signal.with_timeout(DOWNLOAD)).await;
    let removed = tokio::fs::remove_dir_all(&staging).await;
    installed?;
    removed?;
    prune(&folder, &name).await?;
    Ok(Some(path))
}
