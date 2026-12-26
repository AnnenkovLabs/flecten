//! The list of installed extensions, one file per profile.

use std::path::PathBuf;

use fl_base::{Abort, Error, Result, codes};
use fl_proto_services::browser_extensions::{
    BrowserMode, ExtensionBuild, ExtensionMatch, ExtensionPermission, ExtensionSource,
};
use serde::{Deserialize, Serialize};

/// A build as it is stored: what the window sees, and what only the runtime needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BuildRecord {
    pub mode: BrowserMode,
    pub source: ExtensionSource,
    #[serde(rename = "match")]
    pub match_: ExtensionMatch,
    pub from: String,
    pub version: String,
    pub permissions: Vec<ExtensionPermission>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_permissions: Option<Vec<ExtensionPermission>>,
    pub has_popup: bool,
    pub has_options: bool,
    /// The store's id of this package, which recognises the extension when it comes again.
    pub key: String,
    /// Folder of the unpacked copy that its browser loads.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub popup: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<String>,
    /// Changes with every install, so that a running browser knows its copy is old.
    pub stamp: String,
}

impl BuildRecord {
    pub(crate) fn shown(&self, pending: bool) -> ExtensionBuild {
        ExtensionBuild {
            mode: self.mode,
            source: self.source,
            match_: self.match_,
            from: self.from.clone(),
            version: self.version.clone(),
            pending,
            permissions: self.permissions.clone(),
            added_permissions: self.added_permissions.clone(),
            has_popup: self.has_popup,
            has_options: self.has_options,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct ExtensionRecord {
    pub id: String,
    pub name: String,
    pub description: String,
    pub enabled: bool,
    pub builds: Vec<BuildRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

impl ExtensionRecord {
    pub(crate) fn build(&self, mode: BrowserMode) -> Option<&BuildRecord> {
        self.builds.iter().find(|build| build.mode == mode)
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    extensions: Vec<ExtensionRecord>,
}

pub(crate) struct Records {
    file: PathBuf,
    // shortcut: writes are ordered within this process only; lock the file if two runtimes
    // start installing extensions at once.
    writing: tokio::sync::Mutex<()>,
}

impl Records {
    pub(crate) fn new(file: PathBuf) -> Self {
        Self {
            file,
            writing: Default::default(),
        }
    }

    pub(crate) fn read(&self) -> Result<Vec<ExtensionRecord>> {
        match std::fs::read_to_string(&self.file) {
            Ok(text) => Ok(fl_base::json::from_str::<File>(&text)?.extensions),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(Error::file("read", &self.file, error)),
        }
    }

    pub(crate) fn find(&self, id: &str) -> Result<ExtensionRecord> {
        let found = self.read()?.into_iter().find(|record| record.id == id);
        found.ok_or_else(|| {
            let message = format!("No extension {id} is installed. List them first.");
            Error::new(codes::NOT_FOUND, message)
        })
    }

    /// Takes `id` out, and puts `record` at the end when there is one.
    pub(crate) async fn replace(&self, id: &str, record: Option<&ExtensionRecord>) -> Result<()> {
        let _turn = self.writing.lock().await;
        let mut extensions = self.read()?;
        extensions.retain(|item| item.id != id);
        extensions.extend(record.cloned());
        let text = serde_json::to_vec_pretty(&File { extensions })?;
        fl_base::fs::write_atomic(&self.file, text, Some(0o600), &Abort::new()).await
    }
}
