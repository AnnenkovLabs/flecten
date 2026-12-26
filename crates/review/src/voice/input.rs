//! What a `voice.*` command carries, checked.

use fl_base::strings::trim;
use fl_base::{Error, Result, utf16};
use fl_config::{VoiceEngine, is_language_tag};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

const MAX_AUDIO_CHARS: usize = 3_900_000;
const MIME_TYPES: [&str; 5] = [
    "audio/webm",
    "audio/webm;codecs=opus",
    "audio/ogg;codecs=opus",
    "audio/mp4",
    "audio/wav",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Destination {
    pub provider_id: String,
    #[serde(default = "api_engine")]
    pub engine: VoiceEngine,
    pub model: String,
    pub language: String,
}

fn api_engine() -> VoiceEngine {
    VoiceEngine::Api
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AudioInput {
    pub id: String,
    pub audio: String,
    pub mime_type: String,
    /// Another recording follows soon, so a local model stays loaded for it.
    #[serde(default)]
    pub live: bool,
    pub destination: Option<Destination>,
}

#[derive(Deserialize)]
pub(super) struct SpeakInput {
    pub id: String,
    pub text: String,
    pub language: String,
}

/// `voice.check` and `voice.prepare`.
#[derive(Deserialize)]
pub(super) struct SetupInput {
    pub id: String,
    pub language: String,
    pub model: Option<String>,
}

fn invalid(reason: impl std::fmt::Display) -> Error {
    Error::invalid(format!("Invalid voice request: {reason}"))
}

fn read<T: DeserializeOwned>(value: Value) -> Result<T> {
    fl_base::json::from_value(value).map_err(invalid)
}

fn check_id(id: &str) -> Result<()> {
    let uuid = id.len() == 36
        && id.bytes().enumerate().all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        });
    uuid.then_some(())
        .ok_or_else(|| invalid("id: expected a UUID"))
}

fn is_spoken(language: &str) -> bool {
    language == "auto"
        || (2..=3).contains(&language.len()) && language.bytes().all(|b| b.is_ascii_lowercase())
}

fn is_base64_text(audio: &str) -> bool {
    let body = audio.trim_end_matches('=');
    (4..=MAX_AUDIO_CHARS).contains(&audio.len())
        && audio.len() - body.len() <= 2
        && !body.is_empty()
        && body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
}

pub(super) fn parse_audio(value: Value) -> Result<AudioInput> {
    let mut input: AudioInput = read(value)?;
    check_id(&input.id)?;
    let destination_fits = input.destination.as_mut().is_none_or(|destination| {
        destination.model = trim(&destination.model).to_owned();
        (1..=200).contains(&utf16::len(&destination.provider_id))
            && (1..=200).contains(&utf16::len(&destination.model))
            && is_spoken(&destination.language)
    });
    let wrong = if !is_base64_text(&input.audio) {
        "audio: expected base64 text of at most 3900000 characters"
    } else if !MIME_TYPES.contains(&input.mime_type.as_str()) {
        "mimeType: expected a type of recorded audio"
    } else if !destination_fits {
        "destination: expected a provider, a model and a language"
    } else {
        return Ok(input);
    };
    Err(invalid(wrong))
}

pub(super) fn parse_speak(value: Value) -> Result<SpeakInput> {
    let input: SpeakInput = read(value)?;
    check_id(&input.id)?;
    if !(1..=1000).contains(&utf16::len(&input.text)) {
        return Err(invalid("text: expected 1 to 1000 characters"));
    }
    if !(2..=35).contains(&input.language.len()) || !is_language_tag(&input.language) {
        return Err(invalid("language: expected a BCP 47 language tag"));
    }
    Ok(input)
}

pub(super) fn parse_setup(value: Value) -> Result<SetupInput> {
    let input: SetupInput = read(value)?;
    check_id(&input.id)?;
    if !is_spoken(&input.language) {
        return Err(invalid("language: expected auto or an ISO 639 code"));
    }
    if input
        .model
        .as_ref()
        .is_some_and(|model| utf16::len(model) > 100)
    {
        return Err(invalid("model: expected at most 100 characters"));
    }
    Ok(input)
}

pub(super) fn parse_id(value: Value) -> Result<String> {
    #[derive(Deserialize)]
    struct Id {
        id: String,
    }
    let Id { id } = read(value)?;
    check_id(&id)?;
    Ok(id)
}
