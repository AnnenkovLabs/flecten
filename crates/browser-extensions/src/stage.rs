//! Downloads and prepares the packages of one extension, without installing anything.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::{Abort, Error, Result, hash};
use fl_proto_services::browser_extensions::{BrowserMode, ExtensionCandidate, ExtensionMatch};
use serde::{Deserialize, Serialize};

use crate::adapt::{adapt, adaptable};
use crate::http::Fetch;
use crate::manifest::{Manifest, describe};
use crate::pairs;
use crate::records::BuildRecord;
use crate::sources::parse_source;
use crate::unpack::{Unpacked, blocking, copy_folder, unpack};

/// The browser a mode is, as the person knows it.
pub fn browser_name(mode: BrowserMode) -> &'static str {
    match mode {
        BrowserMode::Devtools => "Chrome",
        BrowserMode::Browse => "Firefox",
    }
}

pub fn other_mode(mode: BrowserMode) -> BrowserMode {
    match mode {
        BrowserMode::Devtools => BrowserMode::Browse,
        BrowserMode::Browse => BrowserMode::Devtools,
    }
}

/// A build that did not work out, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedBuild {
    pub mode: BrowserMode,
    pub reason: String,
}

impl std::fmt::Display for FailedBuild {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{}: {}", browser_name(self.mode), self.reason)
    }
}

/// What to install: for which browsers (both unless chosen), and the other browser's package as a
/// store address or `adapt`.
#[derive(Debug, Clone, Default)]
pub struct Choice {
    pub modes: Option<Vec<BrowserMode>>,
    pub other: Option<String>,
}

pub(crate) struct Staged {
    /// The unpacked copy waiting to be moved into place; `build.path` is empty until then.
    pub folder: PathBuf,
    pub build: BuildRecord,
    pub name: String,
    pub description: String,
    pub icon: Option<String>,
    pub manifest: Manifest,
}

pub(crate) struct Staging<'a> {
    pub dir: &'a Path,
    pub signal: &'a Abort,
    pub get: &'a Arc<dyn Fetch>,
    pub pairs: PathBuf,
}

impl Staging<'_> {
    fn fresh(&self) -> PathBuf {
        self.dir.join(&hash::uuid()[..8])
    }
}

async fn staged(folder: PathBuf, origin: Unpacked, match_: ExtensionMatch) -> Result<Staged> {
    blocking(move || {
        let manifest = Manifest::read(&folder)?;
        let found = describe(&folder, &manifest);
        Ok(Staged {
            build: BuildRecord {
                mode: origin.mode,
                source: origin.source,
                match_,
                from: origin.from,
                version: found.version,
                permissions: found.permissions,
                added_permissions: None,
                has_popup: found.popup.is_some(),
                has_options: found.options.is_some(),
                key: origin.id,
                path: String::new(),
                popup: found.popup,
                options: found.options,
                stamp: hash::uuid(),
            },
            folder,
            manifest,
            name: found.name,
            description: found.description,
            icon: found.icon,
        })
    })
    .await
}

pub(crate) async fn stage_source(
    from: &str,
    match_: ExtensionMatch,
    staging: &Staging<'_>,
) -> Result<Staged> {
    let folder = staging.fresh();
    let origin = unpack(
        parse_source(from)?,
        folder.clone(),
        staging.signal,
        staging.get,
    )
    .await?;
    staged(folder, origin, match_).await
}

pub(crate) async fn stage_adapted(
    folder: &Path,
    build: &BuildRecord,
    staging: &Staging<'_>,
) -> Result<Staged> {
    let to = other_mode(build.mode);
    if !adaptable(&Manifest::read(folder)?, to) {
        return Err(Error::invalid(format!(
            "This package needs something {} does not have.",
            browser_name(to)
        )));
    }
    let origin = Unpacked {
        id: build.key.clone(),
        mode: to,
        source: build.source,
        from: build.from.clone(),
    };
    let (from, copy) = (folder.to_owned(), staging.fresh());
    let target = copy.clone();
    let key = origin.id.clone();
    blocking(move || {
        copy_folder(&from, &target, 0)?;
        adapt(&target, to, &key)
    })
    .await?;
    staged(copy, origin, ExtensionMatch::Adapted).await
}

/// The other browser's package from an address, which has to be one that browser runs.
pub(crate) async fn stage_other(
    address: &str,
    mode: BrowserMode,
    staging: &Staging<'_>,
) -> Result<Staged> {
    let other = stage_source(address, ExtensionMatch::Store, staging).await?;
    if other.build.mode == mode {
        return Ok(other);
    }
    Err(Error::invalid(format!(
        "{address} is not a {} extension.",
        browser_name(mode)
    )))
}

pub(crate) struct Gathered {
    pub builds: Vec<Staged>,
    pub keys: Vec<String>,
    /// Name, description and icon of the package asked for.
    pub face: (String, String, Option<String>),
    pub candidates: Vec<ExtensionCandidate>,
    pub failed: Vec<FailedBuild>,
    pub adaptable: bool,
}

async fn second_build(
    primary: &Staged,
    other: Option<&str>,
    mode: BrowserMode,
    staging: &Staging<'_>,
) -> Result<Option<Staged>> {
    if other == Some("adapt") {
        return stage_adapted(&primary.folder, &primary.build, staging)
            .await
            .map(Some);
    }
    let address = match other {
        Some(address) => Some(address.to_owned()),
        None => {
            let build = &primary.build;
            pairs::address(
                &staging.pairs,
                build.source,
                &build.key,
                staging.signal,
                staging.get.as_ref(),
            )
            .await?
        }
    };
    match address {
        Some(address) => stage_other(&address, mode, staging).await.map(Some),
        None => Ok(None),
    }
}

pub(crate) async fn gather(from: &str, choice: &Choice, staging: &Staging<'_>) -> Result<Gathered> {
    let both = [BrowserMode::Devtools, BrowserMode::Browse];
    let modes = choice.modes.as_deref().unwrap_or(&both);
    let primary = stage_source(from, ExtensionMatch::Original, staging).await?;
    let missing = other_mode(primary.build.mode);
    let mut failed = Vec::new();
    let mut second = None;
    let mut candidates = Vec::new();
    if modes.contains(&missing) {
        match second_build(&primary, choice.other.as_deref(), missing, staging).await {
            Ok(found) => second = found,
            Err(error) => {
                staging.signal.check()?;
                failed.push(FailedBuild {
                    mode: missing,
                    reason: error.message,
                });
            }
        }
        if second.is_none() {
            // Only Mozilla's store can be searched.
            if primary.build.source
                == fl_proto_services::browser_extensions::ExtensionSource::ChromeWebStore
            {
                candidates =
                    pairs::search_addons(&primary.name, staging.signal, staging.get.as_ref())
                        .await
                        .unwrap_or_default();
            }
            if failed.is_empty() {
                failed.push(FailedBuild {
                    mode: missing,
                    reason: "there is no certain version for it.".into(),
                });
            }
        }
    }
    let adaptable = adaptable(&primary.manifest, missing);
    let face = (
        primary.name.clone(),
        primary.description.clone(),
        primary.icon.clone(),
    );
    let mut builds: Vec<Staged> = [Some(primary), second].into_iter().flatten().collect();
    let keys = builds.iter().map(|item| item.build.key.clone()).collect();
    builds.retain(|item| modes.contains(&item.build.mode));
    // Only the other browser was asked for, so the choices have to travel with the refusal.
    if builds.is_empty() {
        let mut lines: Vec<String> = failed.iter().map(ToString::to_string).collect();
        lines.extend(
            candidates
                .iter()
                .map(|found| format!("Similar: {}, {}.", found.name, found.from)),
        );
        if adaptable {
            lines.push("Or give \"adapt\" as the other build.".into());
        }
        return Err(Error::invalid(lines.join(" ")));
    }
    Ok(Gathered {
        builds,
        keys,
        face,
        candidates,
        failed,
        adaptable,
    })
}
