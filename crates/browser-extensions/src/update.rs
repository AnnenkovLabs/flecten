//! What changes an installed extension: newer versions and the second browser.

use std::path::Path;

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_proto_services::browser_extensions::ExtensionMatch;

use crate::extensions::{Extensions, Installed};
use crate::prepare::{Parts, Prepared};
use crate::records::ExtensionRecord;
use crate::stage::{
    FailedBuild, Staged, Staging, other_mode, stage_adapted, stage_other, stage_source,
};

impl Extensions {
    /// The newest of every build; one that cannot be fetched stays as it is.
    pub fn prepare_update(&self, id: &str, signal: &Abort) -> BoxFuture<'static, Result<Prepared>> {
        let (this, id, signal) = (self.clone(), id.to_owned(), signal.clone());
        Box::pin(async move {
            let dir = this.staging_dir()?;
            let record = this.0.records.find(&id)?;
            let (staged, failed) = newest(&record, &this.staging(&dir, &signal)).await?;
            let Some(first) = staged.first() else {
                let lines: Vec<String> = failed.iter().map(ToString::to_string).collect();
                return Err(Error::invalid(lines.join(" ")));
            };
            let parts = Parts {
                face: (
                    first.name.clone(),
                    first.description.clone(),
                    first.icon.clone(),
                ),
                builds: staged,
                before: Some(record),
                candidates: Vec::new(),
                adaptable: false,
                failed,
            };
            Ok(Prepared::new(&this, &this.0.root, parts, dir))
        })
    }

    /// Adds the missing browser: a store address, or `adapt`.
    pub fn pair(
        &self,
        id: &str,
        other: &str,
        signal: &Abort,
    ) -> BoxFuture<'static, Result<Installed>> {
        let (this, id) = (self.clone(), id.to_owned());
        let (other, signal) = (other.to_owned(), signal.clone());
        Box::pin(async move {
            let dir = this.staging_dir()?;
            let record = this.0.records.find(&id)?;
            let [build] = record.builds.as_slice() else {
                let message = format!("{} already runs in both browsers.", record.name);
                return Err(Error::invalid(message));
            };
            let staging = this.staging(&dir, &signal);
            let item = if other == "adapt" {
                stage_adapted(Path::new(&build.path), build, &staging).await?
            } else {
                stage_other(&other, other_mode(build.mode), &staging).await?
            };
            let parts = Parts {
                builds: vec![item],
                face: (
                    record.name.clone(),
                    record.description.clone(),
                    record.icon.clone(),
                ),
                before: Some(record),
                candidates: Vec::new(),
                adaptable: false,
                failed: Vec::new(),
            };
            Prepared::new(&this, &this.0.root, parts, dir)
                .commit(None)
                .await
        })
    }

    /// A version that asks for more comes switched off; switching it on is the yes.
    pub fn update(&self, id: &str, signal: &Abort) -> BoxFuture<'static, Result<Installed>> {
        let prepared = self.prepare_update(id, signal);
        Box::pin(async move {
            let next = prepared.await?;
            let enabled = (!next.added.is_empty()).then_some(false);
            next.commit(enabled).await
        })
    }
}

async fn newest(
    record: &ExtensionRecord,
    staging: &Staging<'_>,
) -> Result<(Vec<Staged>, Vec<FailedBuild>)> {
    let mut staged: Vec<Staged> = Vec::new();
    let mut failed = Vec::new();
    // Adapted builds are made again from the others, so those come first.
    let mut ordered: Vec<_> = record.builds.iter().collect();
    ordered.sort_by_key(|build| build.match_ == ExtensionMatch::Adapted);
    for build in ordered {
        let fetched = async {
            let item = stage_source(&build.from, ExtensionMatch::Original, staging).await?;
            if item.build.key == build.key {
                return Ok(item);
            }
            Err(Error::invalid(format!(
                "{} now holds another extension. Remove it and install it.",
                build.from
            )))
        };
        let item = if build.match_ == ExtensionMatch::Adapted {
            match staged.iter().find(|other| other.build.key == build.key) {
                Some(other) => stage_adapted(&other.folder, &other.build, staging).await,
                None => match fetched.await {
                    Ok(other) => stage_adapted(&other.folder, &other.build, staging).await,
                    Err(error) => Err(error),
                },
            }
        } else {
            fetched.await
        };
        match item {
            Ok(mut item) => {
                item.build.match_ = build.match_;
                staged.push(item);
            }
            Err(error) => {
                staging.signal.check()?;
                failed.push(FailedBuild {
                    mode: build.mode,
                    reason: error.message,
                });
            }
        }
    }
    Ok((staged, failed))
}
