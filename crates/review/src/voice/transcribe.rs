//! One recording to text: by the local model or by a provider.

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use fl_base::{Abort, Error, Result, utf16};
use fl_config::{HarnessConfig, VoiceConfig, VoiceEngine};
use fl_ports::{SpeechFile, SpeechRequest};
use serde_json::Value;

use super::api::{Operation, VoiceApi};
use super::input::{AudioInput, parse_audio};
use super::{MAX_TEXT, VoiceService};
use crate::runner::lock;

const MAX_API_BYTES: usize = 2 * 1024 * 1024;
const MAX_LOCAL_BYTES: usize = 2_900_044;

fn transcript(body: &str) -> Result<String> {
    let value = fl_base::json::parse(body)?;
    match value["text"].as_str() {
        Some(text) if utf16::len(text) <= MAX_TEXT => Ok(text.to_owned()),
        _ => Err(Error::invalid("The speech recognition reply has no text.")),
    }
}

/// The extension ChatGPT reads, by container type.
fn chatgpt_file(mime: &str, bytes: Vec<u8>) -> SpeechFile {
    let kind = mime.split(';').next().unwrap_or(mime);
    let name = match kind {
        "audio/ogg" => "audio.ogg",
        "audio/mp4" => "audio.m4a",
        "audio/wav" => "audio.wav",
        _ => "audio.webm",
    };
    SpeechFile {
        name: name.to_owned(),
        mime: kind.to_owned(),
        bytes,
    }
}

/// Frees the slot however the transcription ends.
struct Pending<'a>(&'a VoiceService, String);

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        lock(&self.0.0.pending).remove(&self.1);
    }
}

impl VoiceService {
    /// The text of one recording.
    pub async fn transcribe(&self, input: Value) -> Result<String> {
        let input = parse_audio(input)?;
        let abort = Abort::new();
        {
            let mut pending = lock(&self.0.pending);
            if !pending.is_empty() {
                return Err(Error::invalid("Transcription already in progress."));
            }
            pending.insert(input.id.clone(), abort.clone());
        }
        let _slot = Pending(self, input.id.clone());
        let config = (self.0.config)();
        let voice = config.voice.clone().unwrap_or_default();
        let engine = input
            .destination
            .as_ref()
            .map(|destination| destination.engine)
            .or(voice.engine)
            .unwrap_or(VoiceEngine::Api);
        let limit = match engine {
            VoiceEngine::Api => MAX_API_BYTES,
            VoiceEngine::Local => MAX_LOCAL_BYTES,
        };
        let bytes = STANDARD
            .decode(&input.audio)
            .ok()
            .filter(|bytes| bytes.len() <= limit)
            .ok_or_else(|| Error::invalid("Recording exceeds 90 seconds or is corrupted."))?;
        let abort = Abort::any(&[abort, self.0.lifetime.clone()]);
        match engine {
            VoiceEngine::Local => self.local(&input, &voice, bytes, &abort).await,
            VoiceEngine::Api => {
                let signal = abort.with_timeout(Duration::from_secs(60));
                self.remote(&input, &config, &voice, bytes, &signal).await
            }
        }
    }

    async fn local(
        &self,
        input: &AudioInput,
        voice: &VoiceConfig,
        bytes: Vec<u8>,
        abort: &Abort,
    ) -> Result<String> {
        if input.mime_type != "audio/wav" {
            return Err(Error::invalid(
                "Local speech recognition requires 16 kHz mono PCM16 WAV.",
            ));
        }
        let destination = input.destination.as_ref();
        let model = self.installed_model(
            destination
                .map(|d| d.model.as_str())
                .or(voice.local.model.as_deref()),
        )?;
        let language = destination.map_or(&voice.language, |d| &d.language);
        let signal = abort.with_timeout(Duration::from_secs(300));
        let spoken = self.spoken_language(model, language, &signal).await?;
        self.0
            .speech
            .transcribe(model, &spoken, &bytes, &signal, input.live)
            .await
    }

    async fn remote(
        &self,
        input: &AudioInput,
        config: &HarnessConfig,
        voice: &VoiceConfig,
        bytes: Vec<u8>,
        signal: &Abort,
    ) -> Result<String> {
        let destination = input.destination.as_ref();
        let configured = Some(voice.provider.as_str()).filter(|id| !id.is_empty());
        let id = destination
            .map(|d| d.provider_id.as_str())
            .or(configured)
            .unwrap_or(&config.provider);
        let api = VoiceApi::new(config, id, Operation::Transcriptions)?;
        let backend = self.0.backend.as_ref();
        if api.signed_in() {
            let file = chatgpt_file(&input.mime_type, bytes);
            let (status, body) = backend.chatgpt(file, signal).await?;
            if !(200..300).contains(&status) {
                return Err(Error::invalid(format!(
                    "ChatGPT could not transcribe ({status})."
                )));
            }
            return transcript(&body);
        }
        let model = destination.map_or(&voice.model, |d| &d.model);
        let language = destination.map_or(&voice.language, |d| &d.language);
        let extension = match input.mime_type.as_str() {
            "audio/wav" => "wav",
            "audio/mp4" => "mp4",
            mime if mime.starts_with("audio/ogg") => "ogg",
            _ => "webm",
        };
        let mut fields = vec![
            ("model", model.clone()),
            ("response_format", "json".to_owned()),
        ];
        if language != "auto" {
            fields.push(("language", language.clone()));
        }
        let request = SpeechRequest {
            url: api.url()?,
            headers: api.headers(backend)?,
            proxy: api.proxy(),
            fields,
            file: SpeechFile {
                name: format!("voice.{extension}"),
                mime: input.mime_type.clone(),
                bytes,
            },
        };
        transcript(&backend.post(request, signal).await?)
    }
}
