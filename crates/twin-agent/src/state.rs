//! The Twin of one project: its saved state and the import in progress.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use TwinTrainingState::{Cancelled, Error as Failed, Idle, Learning, Reading};
use fl_base::paths::home_dir;
use fl_base::{Abort, BoxFuture, Error, Result, Serializer, codes, time, utf16};
use fl_proto_services::twin::{
    TwinCandidate, TwinEntry, TwinLimits, TwinSample, TwinSnapshot, TwinSource, TwinTraceStep,
    TwinTraining, TwinTrainingState, TwinUsage,
};
use fl_twin_data::{
    SourceDiscovery, TWIN_MAX_CANDIDATES, TWIN_MAX_PROFILE_ENTRIES, TwinState, TwinStateStore,
    empty_twin_state, idle_training, source_definitions,
};
use serde_json::Value;

use crate::answer::{cleaned, is_clean};
use crate::project::TwinOptions;
use crate::target::inner;
use crate::watch::TwinWatch;

/// What changes while Twin runs.
pub(crate) struct Live {
    pub state: TwinState,
    pub discoveries: Vec<SourceDiscovery>,
    /// Stops the import in progress.
    pub import: Option<Abort>,
    pub samples: Vec<TwinSample>,
    pub trace: Vec<TwinTraceStep>,
}

pub(crate) struct Project {
    pub options: Arc<TwinOptions>,
    pub store: TwinStateStore,
    pub sources: Vec<TwinSource>,
    pub home: PathBuf,
    pub watch: TwinWatch,
    /// Ends with Twin.
    pub lifetime: Abort,
    /// An import holds it until its result is saved.
    pub imports: Serializer,
    saves: Serializer,
    /// Aborted when Twin is switched off, and replaced by the next one.
    switch: Mutex<Abort>,
    live: Mutex<Live>,
    /// Why the saved state could not be read. It then stays as it is on the disk.
    load_error: Option<String>,
}

impl Project {
    pub async fn open(options: TwinOptions) -> Arc<Self> {
        let store = TwinStateStore::new(&options.cwd, options.home.as_deref());
        let (state, load_error) = match store.load().await {
            Ok(state) => (state, None),
            Err(error) => {
                let mut state = empty_twin_state();
                state.training.state = Failed;
                // The window takes no longer message.
                state.training.message = utf16::head(&error.message, 2000).to_owned();
                (state, Some(error.message))
            }
        };
        let options = Arc::new(options);
        let home = options.home.clone().unwrap_or_else(home_dir);
        let sources = source_definitions(&options.cwd, &home);
        let discoveries = sources.iter().map(|source| SourceDiscovery {
            source: source.clone(),
            files: Vec::new(),
            databases: Vec::new(),
            cwd: options.cwd.clone(),
            home: home.clone(),
        });
        let live = Live {
            state,
            discoveries: discoveries.collect(),
            import: None,
            samples: Vec::new(),
            trace: Vec::new(),
        };
        Arc::new(Self {
            watch: TwinWatch::new(options.clone(), store.library.folder.clone()),
            options,
            store,
            sources,
            home,
            lifetime: Abort::new(),
            imports: Serializer::new(),
            saves: Serializer::new(),
            switch: Mutex::default(),
            live: Mutex::new(live),
            load_error,
        })
    }

    pub fn live(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends the looks and lessons that run when Twin is switched off.
    pub fn switched_off(&self) -> Abort {
        self.switch
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn switch_off(&self) {
        let mut switch = self.switch.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *switch).cancel();
    }

    pub fn secrets(&self) -> Vec<String> {
        (self.options.secrets)()
    }

    pub fn is_broken(&self) -> bool {
        self.load_error.is_some()
    }

    pub fn writable(&self) -> Result<()> {
        match &self.load_error {
            Some(reason) => Err(Error::internal(reason.clone())),
            None => Ok(()),
        }
    }

    /// Fails with `reason` when `value` holds something that looks like a credential.
    pub fn check_clean(&self, value: &Value, reason: &str) -> Result<()> {
        match is_clean(value, &self.secrets()) {
            true => Ok(()),
            false => Err(Error::invalid(reason)),
        }
    }

    /// Saves `next` and what the library gained meanwhile. Only the work of `in_turn` calls it.
    pub async fn save(&self, next: TwinState, signal: &Abort) -> Result<()> {
        self.writable()?;
        let current = self.live().state.clone();
        let saved = self.store.save(current, next, signal.clone()).await?;
        self.live().state = saved;
        Ok(())
    }

    /// Edits the state after every earlier change is saved, and saves it. It takes its place now.
    pub fn change(
        self: &Arc<Self>,
        signal: &Abort,
        edit: impl FnOnce(&mut TwinState) -> Result<()> + Send + 'static,
    ) -> BoxFuture<'static, Result<()>> {
        let (project, own) = (self.clone(), signal.clone());
        let work = async move {
            project.writable()?;
            let mut next = project.live().state.clone();
            edit(&mut next)?;
            project.save(next, &own).await
        };
        self.saves.run("save twin", Box::pin(work), signal)
    }

    /// Ends an import as failed. The window shows the reason even when it cannot be saved.
    pub async fn record_failure(self: &Arc<Self>, error: &Error, is_stopped: bool) {
        let project = self.clone();
        let secrets = self.secrets();
        let message = move |text: &str| {
            let text = cleaned(text, &secrets);
            utf16::head(&text, 2000).to_owned()
        };
        let reason = message(&error.message);
        let usage = inner(error).map_or_else(TwinUsage::default, |failure| failure.usage.clone());
        let work = async move {
            let mut next = project.live().state.clone();
            next.training.state = if is_stopped { Cancelled } else { Failed };
            next.training.usage = usage;
            next.training.message = reason;
            let mut training = next.training.clone();
            if let Err(error) = project.save(next, &Abort::new()).await {
                training.message = message(&format!(
                    "{}\nTraining status could not be saved: {}",
                    training.message, error.message
                ));
                project.live().state.training = training;
            }
            Ok(())
        };
        let _ = self
            .saves
            .run("save twin", Box::pin(work), &Abort::new())
            .await;
    }

    /// Takes the cases another project learned meanwhile, in turn with the saves, or it would undo
    /// them.
    async fn refresh(self: &Arc<Self>) -> Result<()> {
        if self.is_broken() {
            return Ok(());
        }
        let project = self.clone();
        let work = async move {
            // An unreadable library shows up at the next save; the known cases stay until then.
            if let Ok(Some(content)) = project.store.library.changed().await {
                let state = &mut project.live().state;
                state.entries = content.entries;
                state.processed = content.processed;
            }
            Ok(())
        };
        self.saves
            .run("refresh twin", Box::pin(work), &Abort::new())
            .await
    }

    pub async fn get(self: Arc<Self>) -> Result<TwinSnapshot> {
        self.refresh().await?;
        Ok(self.snapshot())
    }

    /// What the window shows.
    pub fn snapshot(&self) -> TwinSnapshot {
        let model = {
            let live = self.live();
            let is_idle = live.state.training.state == Idle;
            is_idle.then(|| live.state.training_model.clone())
        };
        // An idle import shows the model it would ask.
        let target = model.and_then(|model| (self.options.target)(model.as_ref()).ok());
        let live = self.live();
        let state = &live.state;
        let mut training = state.training.clone();
        if let Some(target) = target {
            training.provider = target.model.provider_id;
            training.model = target.model.model;
        }
        if live.import.is_some() {
            if !matches!(training.state, Reading | Learning) {
                training.state = Learning;
            }
            training.samples = Some(live.samples.clone()).filter(|samples| !samples.is_empty());
            training.trace = Some(live.trace.clone()).filter(|trace| !trace.is_empty());
        }
        let sources = live.discoveries.iter().map(|found| TwinSource {
            selected: state.source_ids.contains(&found.source.id),
            ..found.source.clone()
        });
        TwinSnapshot {
            enabled: state.enabled,
            training_model: state.training_model.clone(),
            sources: sources.collect(),
            candidates: state.candidates.clone(),
            entries: state.entries.clone(),
            training,
            limits: TwinLimits {
                max_candidates: TWIN_MAX_CANDIDATES as i64,
                max_profile_entries: TWIN_MAX_PROFILE_ENTRIES as i64,
            },
        }
    }
}

/// Adds a case the user confirmed; one that is already there stays as it is.
pub(crate) fn append_entry(entries: &mut Vec<TwinEntry>, candidate: TwinCandidate) -> Result<()> {
    if entries
        .iter()
        .any(|entry| entry.candidate.id == candidate.id)
    {
        return Ok(());
    }
    if entries.len() >= TWIN_MAX_PROFILE_ENTRIES {
        return Err(Error::new(
            codes::TOO_LARGE,
            "Twin profile is full. Forget an obsolete trait before adding another.",
        ));
    }
    entries.push(TwinEntry {
        candidate,
        revision: 1,
        updated_at: time::now_iso(),
    });
    Ok(())
}

/// The training fields of a new import.
pub(crate) fn reading(provider: &str, model: &str) -> TwinTraining {
    TwinTraining {
        state: Reading,
        provider: provider.to_owned(),
        model: model.to_owned(),
        ..idle_training()
    }
}
