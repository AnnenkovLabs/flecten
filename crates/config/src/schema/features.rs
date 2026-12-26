use fl_proto::model_choice::ModelChoice;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto::str_enum;
use indexmap::IndexMap;
use serde::{Deserialize, Deserializer, Serialize};

str_enum!(VoiceEngine { Api = "api", Local = "local" });
str_enum!(SpeechEngine { Supertonic = "supertonic", Api = "api", Off = "off" });
str_enum!(SkillTrust { Trusted = "trusted", Untrusted = "untrusted" });
str_enum!(SkillSourceId {
    UserClaude = "user-claude", UserAgents = "user-agents", UserFlecten = "user-flecten",
    ProjectClaude = "project-claude", ProjectAgents = "project-agents",
    ProjectFlecten = "project-flecten",
});

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LocalVoiceOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// Spoken answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechConfig {
    pub engine: SpeechEngine,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub voice: String,
    #[serde(serialize_with = "fl_base::json::js_f64")]
    pub speed: f64,
    /// Creates the environment of the local engine; not shown in Settings.
    pub python: String,
}

impl Default for SpeechConfig {
    fn default() -> Self {
        SpeechConfig {
            engine: SpeechEngine::Off,
            provider: None,
            model: None,
            voice: "F1".to_owned(),
            speed: 1.05,
            python: "python3".to_owned(),
        }
    }
}

/// Settings saved before the switch to one local engine name the removed engines.
fn voice_engine<'de, D: Deserializer<'de>>(input: D) -> Result<Option<VoiceEngine>, D::Error> {
    let name: Option<String> = Option::deserialize(input)?;
    name.map(|name| match name.as_str() {
        "api" => Ok(VoiceEngine::Api),
        "local" | "faster-whisper" | "vosk" => Ok(VoiceEngine::Local),
        _ => Err(serde::de::Error::custom("engine: expected api or local")),
    })
    .transpose()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceConfig {
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "voice_engine"
    )]
    pub engine: Option<VoiceEngine>,
    pub provider: String,
    pub model: String,
    /// `auto` or an ISO 639 code.
    pub language: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speech: Option<SpeechConfig>,
    pub local: LocalVoiceOptions,
}

impl Default for VoiceConfig {
    fn default() -> Self {
        VoiceConfig {
            engine: None,
            provider: String::new(),
            model: "whisper-1".to_owned(),
            language: "auto".to_owned(),
            speech: None,
            local: LocalVoiceOptions::default(),
        }
    }
}

/// An empty provider follows the working model's provider; an empty model picks or turns off.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VisionConfig {
    pub provider: String,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<ReasoningEffort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
}

/// An empty model turns small-task generation off.
pub type SmallTasksConfig = VisionConfig;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TwinConfig {
    /// Unset follows the main default model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelChoice>,
}

fn auto() -> String {
    "auto".to_owned()
}

fn translation_timeout() -> u64 {
    60_000
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationConfig {
    #[serde(default)]
    pub enabled: bool,
    pub provider: String,
    pub model: String,
    /// BCP 47, or "auto" to follow the current user message.
    #[serde(default = "auto")]
    pub language: String,
    #[serde(default = "translation_timeout")]
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConversationConfig {
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub talker: Option<ModelChoice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker: Option<ModelChoice>,
}

impl Default for ConversationConfig {
    fn default() -> Self {
        ConversationConfig {
            enabled: true,
            talker: None,
            worker: None,
        }
    }
}

fn yes() -> bool {
    true
}

/// Background choice of skills for every task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkillScoutConfig {
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelChoice>,
}

fn sources<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<SkillSourceId>, D::Error> {
    let names = Vec::<String>::deserialize(deserializer)?;
    let source = |name: String| {
        let name = match name.as_str() {
            "user-liquid" => "user-flecten",
            "project-liquid" => "project-flecten",
            other => other,
        };
        let known = SkillSourceId::ALL
            .iter()
            .copied()
            .find(|s| s.as_str() == name);
        known.ok_or_else(|| serde::de::Error::custom(format!("unknown skill source \"{name}\"")))
    };
    names.into_iter().map(source).collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillsConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trust: Option<IndexMap<String, SkillTrust>>,
    #[serde(deserialize_with = "sources")]
    pub sources: Vec<SkillSourceId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub builtin: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scout: Option<SkillScoutConfig>,
}

impl Default for SkillsConfig {
    fn default() -> Self {
        SkillsConfig {
            trust: None,
            sources: SkillSourceId::ALL.to_vec(),
            builtin: None,
            scout: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct ModulesConfig {
    pub enabled: bool,
    pub marketplaces: Vec<String>,
    pub dirs: Vec<String>,
    pub roots: Vec<String>,
    pub trusted: IndexMap<String, String>,
    pub development: Vec<String>,
    pub disabled: Vec<String>,
    pub interfaces: Vec<String>,
    pub max_active: u64,
    pub context_characters: u64,
}

impl Default for ModulesConfig {
    fn default() -> Self {
        ModulesConfig {
            enabled: true,
            marketplaces: Vec::new(),
            dirs: Vec::new(),
            roots: vec![".agents/modules".to_owned()],
            trusted: IndexMap::new(),
            development: Vec::new(),
            disabled: Vec::new(),
            interfaces: Vec::new(),
            max_active: 16,
            context_characters: 32_000,
        }
    }
}
