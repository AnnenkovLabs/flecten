//! The folder of the engine and the models, and the pinned downloads that fill it.

use std::path::{Path, PathBuf};

use fl_base::{Abort, Error, Result, env};
use fl_ports::SpeechBackend;

use super::download::{Download, download, size_of};
use super::models::VoiceModel;
use super::process::run;

pub(super) const ENGINE_VERSION: &str = "0.6.0";
const ENGINE_BASE: &str = "https://github.com/handy-computer/transcribe.cpp/releases/download";
pub(super) const MODEL_BASE: &str = "https://huggingface.co";

struct Pin {
    name: &'static str,
    bytes: u64,
    sha256: &'static str,
}

fn engine_pin() -> Option<Pin> {
    let pin = |name, bytes, sha256| {
        Some(Pin {
            name,
            bytes,
            sha256,
        })
    };
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => pin(
            "linux-x86_64-cpu-vulkan",
            22_614_272,
            "6c5825c73f98f7413c66450fabb31e9c3213434f9491356aa78e09ea8964da6d",
        ),
        ("linux", "aarch64") => pin(
            "linux-aarch64-cpu-vulkan",
            18_271_700,
            "22f68478b923c78cb3a9bd2e7a014dc3f978397db81cffc379d47c53299184f4",
        ),
        ("macos", "aarch64") => pin(
            "macos-arm64-metal",
            2_823_711,
            "fd0449374270bf29e38669dbb503d9ab646b0ee6f04a6fff208f2e76c41bde2a",
        ),
        ("macos", "x86_64") => pin(
            "macos-x86_64-cpu",
            1_913_238,
            "0b5382a82b973c6d2bed58a6fb309af0eb863fc3296a220d5f548dc2c7c3967f",
        ),
        ("windows", "x86_64") => pin(
            "windows-x86_64-cpu-vulkan",
            18_044_508,
            "d30604227513b5b6545544940806379b5d4e2349efd47265d4db6611cdab453f",
        ),
        _ => None,
    }
}

/// The folder of runtimes and models.
pub(super) fn voice_home() -> PathBuf {
    let set = |value: Option<String>| {
        value
            .map(|v| fl_base::strings::trim(&v).to_owned())
            .filter(|v| !v.is_empty())
    };
    if let Some(explicit) = set(env::product("VOICE_HOME")) {
        return PathBuf::from(explicit);
    }
    let home = fl_base::paths::home_dir();
    let cache = if cfg!(windows) {
        set(env::text("LOCALAPPDATA"))
            .map(PathBuf::from)
            .unwrap_or(home)
    } else if cfg!(target_os = "macos") {
        home.join("Library").join("Caches")
    } else {
        set(env::text("XDG_CACHE_HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".cache"))
    };
    let preferred = cache.join("flecten").join("voice");
    let legacy = cache.join("liquid-harness").join("voice");
    if !preferred.exists() && legacy.exists() {
        legacy
    } else {
        preferred
    }
}

pub(super) fn engine_dir(home: &Path) -> PathBuf {
    home.join("runtimes")
        .join(format!("transcribe-{ENGINE_VERSION}"))
}

pub(super) fn library_name() -> &'static str {
    if cfg!(windows) {
        "transcribe.dll"
    } else if cfg!(target_os = "macos") {
        "libtranscribe.dylib"
    } else {
        "libtranscribe.so"
    }
}

pub(super) fn engine_installed(home: &Path) -> bool {
    engine_dir(home).join(library_name()).exists()
}

pub(super) fn model_path(home: &Path, model: &VoiceModel) -> PathBuf {
    home.join("models").join("transcribe").join(&model.file)
}

pub(super) fn model_installed(home: &Path, model: &VoiceModel) -> bool {
    size_of(&model_path(home, model)) == Some(model.bytes)
}

pub(super) async fn install_engine(
    home: &Path,
    signal: &Abort,
    progress: &(dyn Fn(u64, u64) + Send + Sync),
    backend: &dyn SpeechBackend,
) -> Result<()> {
    if engine_installed(home) {
        return Ok(());
    }
    let pin = engine_pin().ok_or_else(|| {
        Error::invalid("Local speech recognition is not available for this system.")
    })?;
    let runtimes = home.join("runtimes");
    let asset = format!("transcribe-native-{ENGINE_VERSION}-{}.tar.gz", pin.name);
    let archive = runtimes.join(&asset);
    let file = Download {
        url: format!("{ENGINE_BASE}/v{ENGINE_VERSION}/{asset}"),
        path: &archive,
        bytes: pin.bytes,
        sha256: pin.sha256,
    };
    download(file, signal, &|received| progress(received, pin.bytes)).await?;
    let staging = runtimes.join(format!(".extract-{}", fl_base::hash::uuid()));
    let failed = |error| Error::file("install", &staging, error);
    tokio::fs::create_dir_all(&staging).await.map_err(failed)?;
    let unpacked = async {
        let archive_text = archive.to_string_lossy();
        let staging_text = staging.to_string_lossy();
        let args = ["-xzf", &archive_text, "-C", &staging_text];
        run(
            "tar".as_ref(),
            &args,
            "tar is not installed.",
            signal,
            backend,
        )
        .await?;
        let engine = engine_dir(home);
        let _ = tokio::fs::remove_dir_all(&engine).await;
        let inside = staging.join(format!("transcribe-native-{}", pin.name));
        tokio::fs::rename(inside, &engine).await.map_err(failed)?;
        let _ = tokio::fs::remove_file(&archive).await;
        Ok(())
    }
    .await;
    let _ = tokio::fs::remove_dir_all(&staging).await;
    unpacked
}

pub(super) async fn install_model(
    home: &Path,
    model: &VoiceModel,
    base: &str,
    signal: &Abort,
    progress: &(dyn Fn(u64) + Send + Sync),
) -> Result<()> {
    let path = model_path(home, model);
    let file = Download {
        url: format!(
            "{base}/{}/resolve/{}/{}",
            model.repo, model.revision, model.file
        ),
        path: &path,
        bytes: model.bytes,
        sha256: &model.sha256,
    };
    download(file, signal, progress).await
}
