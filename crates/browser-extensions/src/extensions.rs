//! The extensions of this person's agent browser: one item, up to one build for each browser.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Error, Result, hash};
use fl_proto_services::browser_extensions::{BrowserExtension, BrowserMode, ExtensionOffer};
use serde::{Deserialize, Serialize};

use crate::http::Fetch;
use crate::prepare::{Parts, Prepared, StagingDir, folder_name};
use crate::records::{ExtensionRecord, Records};
use crate::running::{Chrome, Loadable, Running, loadable};
use crate::stage::{Choice, FailedBuild, Staging, gather};

/// The installed item; `failed` says which browser did not get its build, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Installed {
    #[serde(flatten)]
    pub extension: BrowserExtension,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<FailedBuild>,
}

pub(crate) struct Inner {
    pub(crate) root: PathBuf,
    pub(crate) records: Records,
    get: Arc<dyn Fetch>,
    running: Running,
}

/// Cheap to clone; all clones are one list.
#[derive(Clone)]
pub struct Extensions(pub(crate) Arc<Inner>);

fn remove_folder(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(Error::file("remove", path, error))
        }
        _ => Ok(()),
    }
}

impl Extensions {
    /// `profile` is the folder of the person's browser data.
    pub fn new(profile: &Path, get: Arc<dyn Fetch>, chrome: Arc<dyn Chrome>) -> Self {
        let root = profile.join("extensions");
        Self(Arc::new(Inner {
            records: Records::new(root.join("index.json")),
            running: Running::new(chrome),
            root,
            get,
        }))
    }

    pub(crate) fn view(&self, record: &ExtensionRecord) -> BrowserExtension {
        self.0.running.view(record)
    }

    pub fn list(&self) -> Result<Vec<BrowserExtension>> {
        let records = self.0.records.read()?;
        Ok(records.iter().map(|record| self.view(record)).collect())
    }

    async fn delete(&self, id: &str) -> Result<()> {
        let mut record = self.0.records.find(id)?;
        let folder = self.0.root.join(folder_name(id)?);
        self.0.records.replace(id, None).await?;
        record.enabled = false;
        self.0.running.apply(&record).await?;
        // Only our copy: a folder the extension was installed from stays where it is.
        remove_folder(&folder)
    }

    pub fn remove(&self, id: &str) -> BoxFuture<'static, Result<()>> {
        let (this, id) = (self.clone(), id.to_owned());
        Box::pin(async move { this.delete(&id).await })
    }

    /// Puts staged builds in place of the installed ones of the same browser.
    pub(crate) async fn place(
        &self,
        record: ExtensionRecord,
        staged: Vec<(BrowserMode, PathBuf)>,
        mut failed: Vec<FailedBuild>,
    ) -> Result<Installed> {
        let folder = self.0.root.join(folder_name(&record.id)?);
        // Chrome lets go of the old folder before it is replaced.
        self.0.running.chrome.set(record.id.clone(), None).await?;
        fs::create_dir_all(&folder).map_err(|error| Error::file("create", &folder, error))?;
        for (mode, from) in staged {
            let path = folder.join(mode.as_str());
            remove_folder(&path)?;
            fl_base::fs::rename_with_retry(&from, &path)?;
        }
        self.0.records.replace(&record.id, Some(&record)).await?;
        let Err(error) = self.0.running.apply(&record).await else {
            return Ok(Installed {
                extension: self.view(&record),
                failed,
            });
        };
        let lost = FailedBuild {
            mode: BrowserMode::Devtools,
            reason: error.message,
        };
        let mut left = record.clone();
        left.builds.retain(|build| build.mode != lost.mode);
        if left.builds.is_empty() {
            self.delete(&record.id).await?;
            return Err(Error::invalid(lost.to_string()));
        }
        remove_folder(&folder.join(lost.mode.as_str()))?;
        self.0.records.replace(&left.id, Some(&left)).await?;
        self.0.running.apply(&left).await?;
        failed.push(lost);
        Ok(Installed {
            extension: self.view(&left),
            failed,
        })
    }

    pub(crate) fn staging_dir(&self) -> Result<StagingDir> {
        let path = self.0.root.join(format!(".staging-{}", &hash::uuid()[..8]));
        fs::create_dir_all(&path).map_err(|error| Error::file("create", &path, error))?;
        Ok(StagingDir(path))
    }

    pub(crate) fn staging<'a>(&'a self, dir: &'a StagingDir, signal: &'a Abort) -> Staging<'a> {
        Staging {
            dir: &dir.0,
            signal,
            get: &self.0.get,
            pairs: self.0.root.join("pairs.json"),
        }
    }

    pub fn prepare(
        &self,
        from: &str,
        signal: &Abort,
        choice: Choice,
    ) -> BoxFuture<'static, Result<Prepared>> {
        let (this, from, signal) = (self.clone(), from.to_owned(), signal.clone());
        Box::pin(async move {
            let dir = this.staging_dir()?;
            let found = gather(&from, &choice, &this.staging(&dir, &signal)).await?;
            let before = this.0.records.read()?.into_iter().find(|record| {
                record
                    .builds
                    .iter()
                    .any(|build| found.keys.contains(&build.key))
            });
            let parts = Parts {
                builds: found.builds,
                face: found.face,
                before,
                candidates: found.candidates,
                adaptable: found.adaptable,
                failed: found.failed,
            };
            Ok(Prepared::new(&this, &this.0.root, parts, dir))
        })
    }

    /// What installing would bring, without installing.
    pub fn inspect(
        &self,
        from: &str,
        signal: &Abort,
    ) -> BoxFuture<'static, Result<ExtensionOffer>> {
        let prepared = self.prepare(from, signal, Choice::default());
        Box::pin(async move { Ok(prepared.await?.offer) })
    }

    pub fn install(
        &self,
        from: &str,
        signal: &Abort,
        choice: Choice,
    ) -> BoxFuture<'static, Result<Installed>> {
        let prepared = self.prepare(from, signal, choice);
        Box::pin(async move { prepared.await?.commit(None).await })
    }

    pub fn enable(&self, id: &str, enabled: bool) -> BoxFuture<'static, Result<BrowserExtension>> {
        let (this, id) = (self.clone(), id.to_owned());
        Box::pin(async move {
            let mut record = this.0.records.find(&id)?;
            record.enabled = enabled;
            if enabled {
                for build in &mut record.builds {
                    build.added_permissions = None;
                }
            }
            this.0.records.replace(&id, Some(&record)).await?;
            this.0.running.apply(&record).await?;
            Ok(this.view(&record))
        })
    }

    /// The address of the options page or else the popup, in the running Chrome.
    pub fn page_url(&self, id: &str, options: bool) -> BoxFuture<'static, Result<String>> {
        let (this, id) = (self.clone(), id.to_owned());
        Box::pin(async move {
            let record = this.0.records.find(&id)?;
            let name = &record.name;
            let fail = |text: &str| Error::invalid(format!("{name}{text}"));
            let build = record
                .build(BrowserMode::Devtools)
                .ok_or_else(|| fail(" has no Chrome build; Firefox pages cannot be opened."))?;
            if !record.enabled {
                return Err(fail(" is switched off."));
            }
            let (page, path) = if options {
                ("options", &build.options)
            } else {
                ("popup", &build.popup)
            };
            let path = path
                .as_ref()
                .ok_or_else(|| fail(&format!(" has no {page} page.")))?;
            let runtime = this.0.running.chrome.runtime_id(id).await;
            let runtime = runtime.ok_or_else(|| fail(" is not loaded in the running browser."))?;
            Ok(format!("chrome-extension://{runtime}/{path}"))
        })
    }

    /// What a Chrome that has just started is to load.
    pub fn chrome_loads(&self) -> Result<Vec<Loadable>> {
        Ok(self.0.records.read()?.iter().filter_map(loadable).collect())
    }

    /// Folders for a Camoufox about to start; what it gets counts as current from now on.
    pub fn firefox_paths(&self) -> Result<Vec<String>> {
        Ok(self.0.running.firefox_paths(&self.0.records.read()?))
    }

    /// Call when the Camoufox process has stopped: nothing waits for a restart then.
    pub fn firefox_closed(&self) {
        self.0.running.firefox_closed();
    }

    /// Told, for as long as the caller keeps `listener`, when the running Camoufox has to start
    /// again for a change to take effect.
    pub fn on_restart_needed(&self, listener: &Arc<dyn Fn() + Send + Sync>) {
        self.0.running.on_restart_needed(listener);
    }
}
