//! Learns from the histories the user picked.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, Error, Result, codes, task};
use fl_proto_services::twin::{TwinSnapshot, TwinSource, TwinTrain};
use fl_twin_data::{SourceDiscovery, TWIN_MAX_CANDIDATES, discover_source};
use futures_util::future::try_join_all;
use serde_json::Value;

use crate::edits::distinct;
use crate::state::{Project, reading};

const SCAN_TIMEOUT: Duration = Duration::from_secs(15);

/// Clears what the window shows of an import, also when it panicked.
struct Running(Arc<Project>);

impl Drop for Running {
    fn drop(&mut self) {
        let mut live = self.0.live();
        live.import = None;
        live.samples.clear();
        live.trace.clear();
    }
}

impl Project {
    pub async fn discover(
        &self,
        sources: impl Iterator<Item = &TwinSource>,
        signal: &Abort,
    ) -> Result<Vec<SourceDiscovery>> {
        let cwd = &self.options.cwd;
        let found = sources.map(|source| {
            discover_source(
                source.clone(),
                cwd.clone(),
                self.home.clone(),
                signal.clone(),
            )
        });
        try_join_all(found).await
    }

    /// Looks for histories on this machine.
    pub async fn scan(self: Arc<Self>) -> Result<TwinSnapshot> {
        self.writable()?;
        if self.live().import.is_some() {
            return Err(Error::invalid(
                "Wait for Twin learning to finish or cancel it before scanning.",
            ));
        }
        let signal = self.lifetime.with_timeout(SCAN_TIMEOUT);
        let found = self.discover(self.sources.iter(), &signal).await?;
        self.live().discoveries = found;
        self.get().await
    }

    /// Starts an import; the snapshots tell how it goes.
    pub async fn train(self: Arc<Self>, input: Value) -> Result<TwinSnapshot> {
        let TwinTrain {
            source_ids,
            training_model,
        } = TwinTrain::parse(input)?;
        self.writable()?;
        let saved_model = {
            let live = self.live();
            self.check_free(live.import.as_ref())?;
            if live.state.candidates.len() > 100 - TWIN_MAX_CANDIDATES {
                return Err(Error::invalid(
                    "Review pending candidates before importing more history.",
                ));
            }
            live.state.training_model.clone()
        };
        let model = training_model.or(saved_model);
        if let Some(model) = &model {
            (self.options.validate_choice)(model)?;
        }
        let target = (self.options.target)(model.as_ref())?;
        let signal = self.lifetime.child();
        let turn = {
            let mut live = self.live();
            self.check_free(live.import.as_ref())?;
            live.import = Some(signal.clone());
            self.imports.turn(&Abort::new())
        };
        let ids = distinct(&source_ids);
        let training = reading(&target.model.provider_id, &target.model.model);
        let picked = ids.clone();
        // This takes its place before the snapshot below, which then already shows it.
        let started = self.change(&signal, move |state| {
            state.training_model = model.or(state.training_model.take());
            state.source_ids = picked;
            state.training = training;
            Ok(())
        });
        let project = self.clone();
        let import = async move {
            let _turn = turn.await;
            let _running = Running(project.clone());
            let work = project.clone().import(started, ids, target, signal.clone());
            // Apart, so that a panic also ends as a failed import.
            if let Err(error) = task::detached("twin import", Box::pin(work)).await {
                project.record_failure(&error, signal.is_aborted()).await;
            }
        };
        task::spawn("twin import", Box::pin(import));
        self.get().await
    }

    fn check_free(&self, import: Option<&Abort>) -> Result<()> {
        match import {
            Some(_) => Err(Error::invalid(
                "Twin is already learning. Cancel the current import first.",
            )),
            None => Ok(()),
        }
    }

    /// Stops the import in progress and waits until its end is saved.
    pub async fn stop_import(&self, reason: &str) {
        if let Some(import) = self.live().import.as_ref() {
            import.abort(Error::new(codes::CANCELLED, reason));
        }
        self.imports.settled().await;
    }
}
