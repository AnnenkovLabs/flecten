//! Spoken answers: synthesis, its setup, and loading both local models ahead of a conversation.

use std::time::Duration;

use fl_base::{Abort, Error, Result};
use fl_config::{SpeechEngine, VoiceEngine};
use fl_ports::SpeechSynthesis;
use serde_json::{Value, json};

use super::VoiceService;
use super::api::{Operation, VoiceApi};
use super::input::{parse_id, parse_speak};
use super::speech_process::Request;
use super::synthesis;
use super::wav::{MAX_WAV_BYTES, speech_wav};
use crate::runner::lock;

/// Frees the id however the request ends.
struct Speaking<'a>(&'a VoiceService, String);

impl Drop for Speaking<'_> {
    fn drop(&mut self) {
        lock(&self.0.0.synthesis).remove(&self.1);
    }
}

impl VoiceService {
    fn speaking(&self, id: String) -> Result<(Speaking<'_>, Abort)> {
        let mut synthesis = lock(&self.0.synthesis);
        if synthesis.contains_key(&id) {
            return Err(Error::invalid("Voice request already in progress."));
        }
        let abort = Abort::new();
        synthesis.insert(id.clone(), abort.clone());
        let abort = Abort::any(&[abort, self.0.lifetime.clone()]);
        Ok((Speaking(self, id), abort))
    }

    async fn synthesize(&self, request: Request, voice: &str, signal: &Abort) -> Result<Vec<u8>> {
        let inner = &self.0;
        inner
            .synthesizer
            .request(
                inner.home.clone(),
                voice,
                request,
                signal,
                inner.backend.as_ref(),
            )
            .await
    }

    /// The audio of one spoken piece of an answer.
    pub async fn speak(&self, input: Value) -> Result<Value> {
        let input = parse_speak(input)?;
        let config = (self.0.config)();
        let speech = Self::speech_config(&config);
        if speech.engine == SpeechEngine::Off {
            return Err(Error::invalid("Speech synthesis is off."));
        }
        let (_slot, abort) = self.speaking(input.id)?;
        let audio = if speech.engine == SpeechEngine::Supertonic {
            let language = input.language.split('-').next().unwrap_or("na");
            let request = Request::Speak {
                text: input.text,
                language: language.to_lowercase(),
                voice: speech.voice.clone(),
                speed: speech.speed,
                max_bytes: MAX_WAV_BYTES,
            };
            let signal = abort.with_timeout(Duration::from_secs(120));
            let default = fl_config::SpeechConfig::default().voice;
            self.synthesize(request, &default, &signal).await?
        } else {
            let id = speech.provider.as_deref().filter(|id| !id.is_empty());
            let api = VoiceApi::new(&config, id.unwrap_or(&config.provider), Operation::Speech)?;
            let backend = self.0.backend.as_ref();
            let speed = serde_json::Number::from_f64(speech.speed);
            let request = SpeechSynthesis {
                url: api.url()?,
                headers: api.headers(backend)?,
                proxy: api.proxy(),
                body: json!({ "model": speech.model.as_deref().unwrap_or("tts-1"),
                    "voice": speech.voice, "input": input.text, "response_format": "wav",
                    "speed": speed })
                .to_string(),
            };
            let signal = abort.with_timeout(Duration::from_secs(60));
            // One request at a time, in the order of the sentences.
            let _turn = tokio::select! {
                biased;
                reason = signal.cancelled() => return Err(reason),
                turn = self.0.api_speech.lock() => turn,
            };
            backend.synthesize(request, MAX_WAV_BYTES, &signal).await?
        };
        serde_json::to_value(speech_wav(&audio)?).map_err(|e| Error::internal(e.to_string()))
    }

    /// Loads the local models before the first words, for a conversation that is about to start.
    pub fn warm(&self) {
        let config = (self.0.config)();
        let Some(voice) = config.voice.as_ref() else {
            return;
        };
        if voice.engine == Some(VoiceEngine::Local) {
            let service = self.clone();
            drop(tokio::spawn(async move {
                let _ = service.status().await;
            }));
        }
        if voice
            .speech
            .as_ref()
            .is_some_and(|s| s.engine == SpeechEngine::Supertonic)
        {
            let service = self.clone();
            let signal = self.0.lifetime.with_timeout(Duration::from_secs(120));
            drop(tokio::spawn(async move {
                let default = fl_config::SpeechConfig::default().voice;
                let _ = service.synthesize(Request::Warm, &default, &signal).await;
            }));
        }
    }

    pub async fn prepare_speech(&self, input: Value) -> Result<Value> {
        let id = parse_id(input)?;
        let config = (self.0.config)();
        let speech = Self::speech_config(&config);
        let (_slot, abort) = self.speaking(id)?;
        let signal = abort.with_timeout(Duration::from_secs(900));
        let backend = self.0.backend.as_ref();
        let home = &self.0.home;
        let setup = synthesis::prepare(home, &speech.python, &speech.voice, &signal, backend);
        serde_json::to_value(setup.await?).map_err(|e| Error::internal(e.to_string()))
    }
}
