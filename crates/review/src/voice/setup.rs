//! `voice.check` and `voice.prepare`, in a slot of their own: a download never blocks dictation.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::{Abort, Error, Result};
use fl_ports::SpeechBackend;
use serde::Serialize;

use super::host::LocalSpeech;
use super::input::SetupInput;
use super::install::{
    MODEL_BASE, engine_installed, install_engine, install_model, model_installed,
};
use super::languages::computer_languages;
use super::models::{
    Computer, Speed, VOICE_MODELS, VoiceModel, knows, mean_error, recommend, speed_on, voice_model,
};
use crate::runner::lock;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelRow {
    id: &'static str,
    name: &'static str,
    bytes: u64,
    languages: Vec<&'static str>,
    missing: Vec<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "fl_base::json::js_f64_opt"
    )]
    error: Option<f64>,
    installed: bool,
    speed: Speed,
}

#[derive(Serialize, Clone)]
struct Download {
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<&'static str>,
    received: u64,
    total: u64,
}

#[derive(Serialize)]
pub(super) struct VoiceSetup {
    engine: bool,
    languages: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    device: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recommended: Option<&'static str>,
    models: Vec<ModelRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    download: Option<Download>,
}

#[derive(Default)]
struct State {
    preparing: Option<(String, Abort)>,
    download: Option<Download>,
    computer: Option<Arc<(String, Computer)>>,
    heard: Option<Vec<String>>,
}

#[derive(Default)]
pub(super) struct LocalSetup(Mutex<State>);

/// Frees the slot however the download ends.
struct Preparing<'a>(&'a LocalSetup);

impl Drop for Preparing<'_> {
    fn drop(&mut self) {
        let mut state = lock(&self.0.0);
        state.preparing = None;
        state.download = None;
    }
}

impl LocalSetup {
    /// The computer's languages as last read.
    pub async fn languages(&self, signal: &Abort) -> Result<Vec<String>> {
        if let Some(heard) = lock(&self.0).heard.clone() {
            return Ok(heard);
        }
        let heard = computer_languages(signal).await?;
        lock(&self.0).heard = Some(heard.clone());
        Ok(heard)
    }

    async fn computer(
        &self,
        speech: &LocalSpeech,
        signal: &Abort,
    ) -> Result<Arc<(String, Computer)>> {
        if let Some(known) = lock(&self.0).computer.clone() {
            return Ok(known);
        }
        let found = Arc::new(speech.devices(signal).await?);
        lock(&self.0).computer = Some(found.clone());
        Ok(found)
    }

    /// Whether the model keeps up with speech, so its words can appear while the user talks.
    pub async fn live(
        &self,
        speech: &LocalSpeech,
        model: &VoiceModel,
        signal: &Abort,
    ) -> Result<bool> {
        let computer = self.computer(speech, signal).await?;
        Ok(speed_on(model, &computer.1) == Speed::Fast)
    }

    async fn describe(
        &self,
        speech: &LocalSpeech,
        language: &str,
        signal: &Abort,
    ) -> Result<VoiceSetup> {
        {
            // Checks during a download follow its progress and keep the languages already read.
            let mut state = lock(&self.0);
            if state.preparing.is_none() {
                state.heard = None;
            }
        }
        let spoken = match language {
            "auto" => self.languages(signal).await?,
            one => vec![one.to_owned()],
        };
        let home = speech.home();
        let engine = engine_installed(home);
        let known = match engine {
            true => Some(self.computer(speech, signal).await?),
            false => None,
        };
        let computer = known.as_deref();
        let models = VOICE_MODELS
            .iter()
            .map(|model| ModelRow {
                id: &model.id,
                name: &model.name,
                bytes: model.bytes,
                languages: model.errors.keys().map(String::as_str).collect(),
                missing: spoken
                    .iter()
                    .filter(|code| !knows(model, code))
                    .cloned()
                    .collect(),
                error: mean_error(model, &spoken).map(|e| (e * 10.0).round() / 10.0),
                installed: model_installed(home, model),
                speed: computer.map_or(Speed::Fast, |c| speed_on(model, &c.1)),
            })
            .collect();
        Ok(VoiceSetup {
            engine,
            device: computer.map(|c| c.0.clone()),
            recommended: computer.and_then(|c| recommend(&c.1, &spoken)),
            languages: spoken,
            models,
            download: lock(&self.0).download.clone(),
        })
    }

    fn progress(&self, model: Option<&'static str>, received: u64, total: u64) {
        lock(&self.0).download = Some(Download {
            model,
            received,
            total,
        });
    }

    pub async fn run(
        &self,
        speech: &LocalSpeech,
        input: SetupInput,
        prepare: bool,
        backend: &dyn SpeechBackend,
        lifetime: &Abort,
    ) -> Result<VoiceSetup> {
        if !prepare {
            let signal = lifetime.with_timeout(Duration::from_secs(15));
            return self.describe(speech, &input.language, &signal).await;
        }
        let wanted = input.model.as_deref().filter(|id| !id.is_empty());
        let model = wanted.and_then(voice_model);
        let abort = Abort::new();
        {
            let mut state = lock(&self.0);
            if state.preparing.is_some() {
                return Err(Error::invalid(
                    "A speech model is already being downloaded.",
                ));
            }
            if wanted.is_some() && model.is_none() {
                return Err(Error::invalid("Unknown speech model."));
            }
            state.preparing = Some((input.id, abort.clone()));
        }
        let _slot = Preparing(self);
        let signal = Abort::any(&[abort, lifetime.clone()]);
        let home = speech.home().to_owned();
        install_engine(
            &home,
            &signal,
            &|received, total| self.progress(None, received, total),
            backend,
        )
        .await?;
        if let Some(model) = model {
            let report = |received| self.progress(Some(&model.id), received, model.bytes);
            install_model(&home, model, MODEL_BASE, &signal, &report).await?;
            report(model.bytes);
            speech.warm_up(model, &signal).await?;
        }
        lock(&self.0).download = None;
        self.describe(speech, &input.language, &signal).await
    }

    pub fn cancel(&self, id: &str) {
        if let Some((preparing, abort)) = &lock(&self.0).preparing
            && preparing == id
        {
            abort.cancel();
        }
    }
}
