//! A package downloaded and unpacked, waiting for a yes; installing it is moving it into place.

use std::path::{Path, PathBuf};

use fl_base::{BoxFuture, Error, Result};
use fl_proto_services::browser_extensions::{BrowserMode, ExtensionOffer, ExtensionPermission};

use crate::extensions::{Extensions, Installed};
use crate::permissions::added_permissions;
use crate::records::ExtensionRecord;
use crate::stage::{FailedBuild, Staged};

/// The staging folder of one preparation; it goes when the preparation does.
pub(crate) struct StagingDir(pub PathBuf);

impl Drop for StagingDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Dropping it discards what was downloaded.
pub struct Prepared {
    /// The item as it would be installed.
    pub offer: ExtensionOffer,
    /// Permissions the installed version did not have; all of them for a new one.
    pub added: Vec<ExtensionPermission>,
    pub failed: Vec<FailedBuild>,
    extensions: Extensions,
    record: ExtensionRecord,
    /// The downloaded builds: their mode and folder, and what each adds.
    staged: Vec<(BrowserMode, PathBuf, Vec<ExtensionPermission>)>,
    updates: bool,
    staging: StagingDir,
}

/// An id must stay one folder name.
pub(crate) fn folder_name(id: &str) -> Result<&str> {
    if id.is_empty() || id.starts_with('.') || id.contains(['/', '\\']) {
        return Err(Error::invalid(format!("Not a usable extension id: {id}")));
    }
    Ok(id)
}

pub(crate) struct Parts {
    pub builds: Vec<Staged>,
    pub face: (String, String, Option<String>),
    pub before: Option<ExtensionRecord>,
    pub candidates: Vec<fl_proto_services::browser_extensions::ExtensionCandidate>,
    pub adaptable: bool,
    pub failed: Vec<FailedBuild>,
}

impl Prepared {
    pub(crate) fn new(extensions: &Extensions, root: &Path, parts: Parts, dir: StagingDir) -> Self {
        let Parts {
            builds,
            face: (name, description, icon),
            before,
            candidates,
            adaptable,
            failed,
        } = parts;
        let id = before
            .as_ref()
            .map(|record| record.id.clone())
            .unwrap_or_else(|| {
                let chrome = builds
                    .iter()
                    .find(|item| item.build.mode == BrowserMode::Devtools);
                chrome
                    .or(builds.first())
                    .map(|item| item.build.key.clone())
                    .unwrap_or_default()
            });
        let mut records = Vec::new();
        let mut staged = Vec::new();
        for item in builds {
            let mut build = item.build;
            let path = root.join(&id).join(build.mode.as_str());
            build.path = path.to_string_lossy().into_owned();
            let had = before.as_ref().and_then(|record| record.build(build.mode));
            let added =
                added_permissions(&build.permissions, had.map_or(&[], |had| &had.permissions));
            staged.push((build.mode, item.folder, added));
            records.push(build);
        }
        let new: Vec<BrowserMode> = records.iter().map(|build| build.mode).collect();
        let kept = before.iter().flat_map(|record| &record.builds);
        records.extend(kept.filter(|old| !new.contains(&old.mode)).cloned());
        let record = ExtensionRecord {
            id,
            name,
            description,
            enabled: before.as_ref().is_none_or(|record| record.enabled),
            builds: records,
            icon,
        };
        Self {
            offer: ExtensionOffer {
                extension: extensions.view(&record),
                candidates,
                adaptable,
            },
            added: staged.iter().flat_map(|item| item.2.clone()).collect(),
            failed,
            extensions: extensions.clone(),
            record,
            staged,
            updates: before.is_some(),
            staging: dir,
        }
    }

    /// Installs it. `Some(false)` installs it switched off, for a later yes; `None` keeps what the
    /// installed one is.
    pub fn commit(self, enabled: Option<bool>) -> BoxFuture<'static, Result<Installed>> {
        Box::pin(async move {
            let mut record = self.record;
            record.enabled = enabled.unwrap_or(record.enabled);
            // Switched off by an update that asks for more: the list shows what is new.
            if !record.enabled && self.updates {
                for (mode, _, added) in &self.staged {
                    let build = record.builds.iter_mut().find(|build| build.mode == *mode);
                    if let Some(build) = build.filter(|_| !added.is_empty()) {
                        build.added_permissions = Some(added.clone());
                    }
                }
            }
            let folders = self
                .staged
                .into_iter()
                .map(|item| (item.0, item.1))
                .collect();
            let done = self.extensions.place(record, folders, self.failed).await;
            drop(self.staging);
            done
        })
    }
}
