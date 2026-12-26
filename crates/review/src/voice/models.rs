//! The catalog of local models and which of them suits a computer.

use std::sync::LazyLock;

use indexmap::IndexMap;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct VoiceModel {
    pub id: String,
    pub name: String,
    pub repo: String,
    pub revision: String,
    pub file: String,
    pub sha256: String,
    pub bytes: u64,
    cpu_speed: f64,
    integrated_speed: f64,
    /// Error percent on private English conversations of the Open ASR Leaderboard.
    conversation: f64,
    /// Error percent on read speech by language the model knows; null where it was not measured.
    pub errors: IndexMap<String, Option<f64>>,
}

pub(super) struct Gpu {
    pub memory: f64,
    pub integrated: bool,
}

pub(super) struct Computer {
    pub memory: f64,
    pub gpu: Option<Gpu>,
}

/// The list is compiled in and a test reads it, so a damaged one never ships.
pub(super) static VOICE_MODELS: LazyLock<Vec<VoiceModel>> =
    LazyLock::new(|| fl_base::json::from_str(include_str!("models.json")).unwrap_or_default());

pub(super) fn voice_model(id: &str) -> Option<&'static VoiceModel> {
    VOICE_MODELS.iter().find(|model| model.id == id)
}

pub(super) fn model_language(code: &str) -> &str {
    match code {
        "fil" => "tl",
        "nb" => "no",
        "jv" => "jw",
        other => other,
    }
}

pub(super) fn knows(model: &VoiceModel, code: &str) -> bool {
    model.errors.contains_key(model_language(code))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Speed {
    Fast,
    Slow,
    NoMemory,
}

pub(super) fn speed_on(model: &VoiceModel, computer: &Computer) -> Speed {
    // The model with its working memory, as measured with every model of the catalog.
    let needs = model.bytes as f64 * 1.5;
    // The system and other programs keep half of the main memory.
    let memory = computer.memory / 2.0;
    if let Some(gpu) = &computer.gpu
        && needs <= if gpu.integrated { memory } else { gpu.memory }
    {
        return if gpu.integrated && model.integrated_speed < 3.0 {
            Speed::Slow
        } else {
            Speed::Fast
        };
    }
    // Without a card that holds the model it runs on the processor.
    if needs > memory {
        Speed::NoMemory
    } else if model.cpu_speed < 3.0 {
        Speed::Slow
    } else {
        Speed::Fast
    }
}

pub(super) fn mean_error(model: &VoiceModel, languages: &[String]) -> Option<f64> {
    let errors: Vec<f64> = languages
        .iter()
        .filter_map(|code| model.errors.get(model_language(code)).copied().flatten())
        .collect();
    (!errors.is_empty()).then(|| errors.iter().sum::<f64>() / errors.len() as f64)
}

pub(super) fn recommend(computer: &Computer, languages: &[String]) -> Option<&'static str> {
    let known = |model: &VoiceModel| languages.iter().filter(|c| knows(model, c)).count();
    let fits: Vec<&'static VoiceModel> = VOICE_MODELS
        .iter()
        .filter(|model| speed_on(model, computer) != Speed::NoMemory)
        .collect();
    let most = fits.iter().map(|model| known(model)).max()?;
    let mut best: Vec<_> = fits.into_iter().filter(|m| known(m) == most).collect();
    let fast = |model: &&VoiceModel| speed_on(model, computer) == Speed::Fast;
    if best.iter().any(fast) {
        best.retain(fast);
    }
    // Read speech alone favours models that stumble on live talk, which dictation is.
    // shortcut: live talk is measured in English only; use the user's language once published.
    let score =
        |model: &VoiceModel| mean_error(model, languages).unwrap_or(100.0) + model.conversation;
    let lowest = best.iter().map(|m| score(m)).fold(f64::INFINITY, f64::min);
    best.retain(|model| score(model) <= lowest + 0.3);
    // A stable sort keeps the order of the catalog between equally fast ones.
    best.sort_by(|a, b| b.cpu_speed.total_cmp(&a.cpu_speed));
    best.first().map(|model| model.id.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recommends_by_languages_memory_and_speed() {
        let card = Computer {
            memory: 16e9,
            gpu: Some(Gpu {
                memory: 8.5e9,
                integrated: false,
            }),
        };
        let plain = |memory| Computer { memory, gpu: None };
        let pick = |computer: &Computer, languages: &[&str]| {
            let languages: Vec<String> = languages.iter().map(|c| (*c).to_owned()).collect();
            recommend(computer, &languages)
        };
        assert_eq!(pick(&card, &["ru", "uk", "en"]), Some("parakeet-ultra"));
        assert_eq!(pick(&card, &["en", "es"]), Some("cohere-transcribe-2.0"));
        // 6 GB leaves out Qwen, which also knows Thai and has the lower error.
        assert_eq!(pick(&plain(6e9), &["en", "th"]), Some("whisper-large-v3"));
        // Read speech alone would pick Whisper, which stumbles on live talk.
        assert_eq!(pick(&card, &["ru"]), Some("parakeet-ultra"));
        assert_eq!(
            pick(&plain(2e9), &["ja"]),
            Some("cohere-transcribe-2.0-nano")
        );
    }
}
