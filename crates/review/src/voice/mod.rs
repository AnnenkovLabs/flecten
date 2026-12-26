//! Dictation and spoken answers. Audio is transient: it never reaches a conversation, disk or a
//! model.

mod api;
mod commands;
mod download;
mod host;
mod host_process;
mod input;
mod install;
mod languages;
mod models;
mod process;
mod setup;
mod speak;
mod speech_process;
mod synthesis;
mod transcribe;
mod wav;

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::{Abort, Error, Result};
use fl_config::{HarnessConfig, SpeechConfig, SpeechEngine, VoiceEngine};
use fl_ports::SpeechBackend;
use serde_json::{Value, json};

use crate::runner::lock;
use api::{Operation, VoiceApi};
use host::LocalSpeech;
use models::{VoiceModel, knows, model_language, voice_model};
use setup::LocalSetup;
use speech_process::SpeechProcess;

pub use commands::commands;
pub use synthesis::resolve_python_command;

const MAX_TEXT: usize = 200_000;

/// The settings of the moment.
pub type VoiceConfigSource = Arc<dyn Fn() -> Arc<HarnessConfig> + Send + Sync>;

struct Inner {
    config: VoiceConfigSource,
    backend: Arc<dyn SpeechBackend>,
    home: PathBuf,
    /// The one transcription, by the id of its request.
    pending: Mutex<HashMap<String, Abort>>,
    /// Speech has its own requests: an answer may be spoken while the next words are recognized.
    synthesis: Mutex<HashMap<String, Abort>>,
    synthesizer: SpeechProcess,
    api_speech: tokio::sync::Mutex<()>,
    lifetime: Abort,
    speech: LocalSpeech,
    setup: LocalSetup,
}

/// Answers the `voice.*` commands.
#[derive(Clone)]
pub struct VoiceService(Arc<Inner>);

impl VoiceService {
    pub fn new(config: VoiceConfigSource, backend: Arc<dyn SpeechBackend>) -> Self {
        Self::with_runtime(config, backend, install::voice_home(), None)
    }

    /// With an own folder of engines and an own recognition helper.
    pub fn with_runtime(
        config: VoiceConfigSource,
        backend: Arc<dyn SpeechBackend>,
        home: PathBuf,
        helper: Option<Vec<OsString>>,
    ) -> Self {
        Self(Arc::new(Inner {
            config,
            backend,
            speech: LocalSpeech::new(helper, home.clone()),
            home,
            pending: Mutex::default(),
            synthesis: Mutex::default(),
            synthesizer: SpeechProcess::default(),
            api_speech: tokio::sync::Mutex::default(),
            lifetime: Abort::new(),
            setup: LocalSetup::default(),
        }))
    }

    fn installed_model(&self, id: Option<&str>) -> Result<&'static VoiceModel> {
        let model = id.and_then(voice_model).ok_or_else(|| {
            Error::invalid("Choose a speech model in Settings -> General -> Voice input.")
        })?;
        let home = &self.0.home;
        if !install::engine_installed(home) || !install::model_installed(home, model) {
            return Err(Error::invalid(
                "The speech model is not downloaded. Open Settings -> General -> Voice input.",
            ));
        }
        Ok(model)
    }

    /// What a local model is told to expect; "auto" lets it hear the language itself.
    async fn spoken_language(
        &self,
        model: &VoiceModel,
        language: &str,
        signal: &Abort,
    ) -> Result<String> {
        let spoken = match language {
            "auto" => self.0.setup.languages(signal).await?,
            one => vec![one.to_owned()],
        };
        Ok(match spoken.as_slice() {
            [only] if knows(model, only) => model_language(only).to_owned(),
            _ => "auto".to_owned(),
        })
    }

    /// What dictation uses now; fails when it cannot work.
    pub async fn status(&self) -> Result<Value> {
        let config = (self.0.config)();
        let voice = config.voice.clone().unwrap_or_default();
        let language = voice.language.as_str();
        if voice.engine == Some(VoiceEngine::Local) {
            let model = self.installed_model(voice.local.model.as_deref())?;
            let signal = &self.0.lifetime;
            let spoken = self.spoken_language(model, language, signal).await?;
            // Asking for the graphics card starts a process too. Two at once compete for the
            // cache of the driver, and the loser compiles for half a minute what the warm-up had
            // prepared.
            let live = self.0.setup.live(&self.0.speech, model, signal).await?;
            signal.check()?;
            self.0.speech.preload(model, &spoken);
            return Ok(
                json!({ "engine": "local", "providerId": "local", "provider": model.name,
                "model": model.id, "language": language, "live": live }),
            );
        }
        let id = Some(voice.provider.as_str())
            .filter(|id| !id.is_empty())
            .unwrap_or(&config.provider);
        let api = VoiceApi::new(&config, id, Operation::Transcriptions)?;
        // ChatGPT dictation has no model to choose.
        let model = if api.signed_in() {
            "ChatGPT"
        } else {
            &voice.model
        };
        Ok(
            json!({ "engine": "api", "providerId": id, "provider": api.label(),
            "model": model, "language": language }),
        )
    }

    fn speech_config(config: &HarnessConfig) -> SpeechConfig {
        let voice = config.voice.as_ref();
        voice.and_then(|v| v.speech.clone()).unwrap_or_default()
    }

    /// Whether answers can be spoken.
    pub async fn speech_status(&self) -> Value {
        let config = (self.0.config)();
        let speech = Self::speech_config(&config);
        let (engine, voice) = (speech.engine, speech.voice.as_str());
        let checked = match engine {
            SpeechEngine::Off => return json!({ "engine": engine, "voice": voice, "ready": false }),
            SpeechEngine::Supertonic => {
                let signal = self.0.lifetime.with_timeout(Duration::from_secs(15));
                let backend = self.0.backend.as_ref();
                synthesis::check(&self.0.home, voice, &signal, backend)
                    .await
                    .map(|setup| {
                        json!({ "engine": engine, "voice": voice, "ready": setup.ready,
                            "message": setup.message })
                    })
            }
            SpeechEngine::Api => {
                let id = speech.provider.as_deref().filter(|id| !id.is_empty());
                VoiceApi::new(&config, id.unwrap_or(&config.provider), Operation::Speech)
                    .map(|_| json!({ "engine": engine, "voice": voice, "ready": true }))
            }
        };
        checked.unwrap_or_else(|error| {
            json!({ "engine": engine, "voice": voice, "ready": false, "message": error.message })
        })
    }

    /// Checks the local engine, or installs it and downloads a model.
    pub async fn setup(&self, input: Value, prepare: bool) -> Result<Value> {
        let input = input::parse_setup(input)?;
        let inner = &self.0;
        let setup = inner
            .setup
            .run(
                &inner.speech,
                input,
                prepare,
                inner.backend.as_ref(),
                &inner.lifetime,
            )
            .await?;
        serde_json::to_value(setup).map_err(|error| Error::internal(error.to_string()))
    }

    pub fn cancel(&self, id: &str) {
        for requests in [&self.0.pending, &self.0.synthesis] {
            if let Some(abort) = lock(requests).get(id) {
                abort.cancel();
            }
        }
        self.0.setup.cancel(id);
    }

    pub fn dispose(&self) {
        self.0.lifetime.cancel();
        self.0.speech.dispose();
        self.0.synthesizer.reset();
    }
}
