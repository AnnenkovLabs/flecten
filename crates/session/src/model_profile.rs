//! How the harness fits a model: how much it explains, and with which tool the model edits files.

use fl_base::env;
use fl_events::prompt_stamp::HarnessArchetype;
use fl_ports::ToolLoading;
use fl_proto::str_enum;
use serde_json::Value;

use crate::calibrated_profiles::load_calibrated_profile;

str_enum!(
    /// Models that were trained alike.
    ModelFamily {
        OpenaiCodex = "openai-codex", Anthropic = "anthropic", Gemini = "gemini",
        Deepseek = "deepseek", GlmKimi = "glm-kimi", OpenWeight = "open-weight",
        Generic = "generic",
    }
);

str_enum!(
    /// How a model changes a file best.
    EditFormat { ApplyPatch = "apply_patch", Edit = "edit", Hashline = "hashline" }
);

/// What the harness knows of a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HarnessProfile {
    pub family: ModelFamily,
    pub archetype: HarnessArchetype,
    pub edit_format: EditFormat,
    /// Open models edit Python better by exact text than by line hashes.
    pub python_edit_format: EditFormat,
    pub keep_write_with_patch: bool,
}

/// A window this small cannot hold the schemas of common and large tools beside the task.
pub const SMALL_CONTEXT_WINDOW: u64 = 100_000;

const GLM_KIMI: [&str; 6] = ["glm", "kimi", "moonshot", "z.ai", "zai", "zhipu"];
const OPEN_WEIGHT_MODELS: [&str; 8] = [
    "qwen", "grok", "minimax", "llama", "mistral", "local", "ollama", "lmstudio",
];
const OPEN_WEIGHT_PROVIDERS: [&str; 4] = ["local", "ollama", "lmstudio", "xai"];
/// Numbers of parameters of small models.
const SMALL_SIZES: [&str; 9] = ["32b", "30b", "27b", "24b", "14b", "13b", "8b", "7b", "3b"];
const SMALL_NAMES: [&str; 7] = [
    "haiku", "mini", "nano", "lite", "local", "ollama", "lmstudio",
];
const FRONTIER_ANTHROPIC: [&str; 11] = [
    "opus-5", "opus 5", "sonnet-5", "sonnet 5", "fable-5", "fable 5", "claude-5", "opus-4-6",
    "opus-4.6", "opus-4-7", "opus-4.7",
];

fn any(text: &str, tokens: &[&str]) -> bool {
    tokens.iter().any(|token| text.contains(token))
}

/// Whether the name has this size as a whole number: `8b` is in `llama-8b`, not in `large-128b`.
fn has_size(name: &str, size: &str) -> bool {
    name.match_indices(size)
        .any(|(at, _)| !name[..at].ends_with(|before: char| before.is_ascii_digit()))
}

fn is_small(id: &str, provider: &str) -> bool {
    !id.contains("minimax")
        && (any(id, &SMALL_NAMES)
            || SMALL_SIZES.iter().any(|size| has_size(id, size))
            || any(provider, &["ollama", "lmstudio"]))
}

fn base_profile(model: &str, provider: &str) -> HarnessProfile {
    use HarnessArchetype::{FrontierMinimal, GuidedSmall, StructuredOpen};
    let id = model.to_lowercase();
    let provider = provider.to_lowercase();
    let profile = |family, archetype, edit_format| HarnessProfile {
        family,
        archetype,
        edit_format,
        python_edit_format: match edit_format {
            EditFormat::Hashline => EditFormat::Edit,
            other => other,
        },
        keep_write_with_patch: edit_format == EditFormat::ApplyPatch,
    };
    let open = || {
        if is_small(&id, &provider) {
            GuidedSmall
        } else {
            StructuredOpen
        }
    };

    if any(&id, &["gpt-5", "gpt-6", "codex"]) && !any(&id, &["oss", "gpt-4"]) {
        let small = any(&id, &["mini", "nano"]);
        let archetype = if small { GuidedSmall } else { FrontierMinimal };
        return profile(ModelFamily::OpenaiCodex, archetype, EditFormat::ApplyPatch);
    }
    if id.contains("claude") || provider.contains("anthropic") {
        let archetype = if id.contains("haiku") {
            GuidedSmall
        } else if any(&id, &FRONTIER_ANTHROPIC) {
            FrontierMinimal
        } else {
            StructuredOpen
        };
        return profile(ModelFamily::Anthropic, archetype, EditFormat::Edit);
    }
    if id.contains("gemini") || any(&provider, &["gemini", "google"]) {
        let frontier = id.contains("gemini-4") && !any(&id, &["flash", "lite"]);
        let archetype = if frontier {
            FrontierMinimal
        } else {
            StructuredOpen
        };
        return profile(ModelFamily::Gemini, archetype, EditFormat::Edit);
    }
    // DeepSeek loses accuracy and spends more tokens with line hashes.
    if id.contains("deepseek") || provider.contains("deepseek") {
        return profile(ModelFamily::Deepseek, open(), EditFormat::Edit);
    }
    if any(&id, &GLM_KIMI) || any(&provider, &GLM_KIMI) {
        return profile(ModelFamily::GlmKimi, open(), EditFormat::Hashline);
    }
    if any(&id, &OPEN_WEIGHT_MODELS) || any(&provider, &OPEN_WEIGHT_PROVIDERS) {
        return profile(ModelFamily::OpenWeight, open(), EditFormat::Hashline);
    }
    profile(ModelFamily::Generic, open(), EditFormat::Edit)
}

/// The profile of a model: what is known of its family, then what was measured on this computer,
/// then `FLECTEN_ARCHETYPE`.
pub fn compile_model_profile(model: &str, provider: Option<&str>) -> HarnessProfile {
    let mut profile = base_profile(model, provider.unwrap_or_default());
    if let Some(measured) = load_calibrated_profile(model, provider, None) {
        profile.archetype = measured.archetype;
        profile.edit_format = measured.edit_format;
        profile.python_edit_format = measured.python_edit_format;
    }
    let forced = env::text("FLECTEN_ARCHETYPE")
        .and_then(|name| fl_base::json::from_value(Value::String(name.to_lowercase())).ok());
    if let Some(archetype) = forced {
        profile.archetype = archetype;
    }
    profile
}

/// Whether the model needs little of the harness around it.
pub fn is_frontier_model(model: &str, provider: Option<&str>) -> bool {
    compile_model_profile(model, provider).archetype == HarnessArchetype::FrontierMinimal
}

/// Which tools wait behind `tool_search`: each level includes those before it.
pub fn tools_wait_up_to(
    model: &str,
    provider: Option<&str>,
    context_window: Option<u64>,
) -> ToolLoading {
    if context_window.is_some_and(|window| window <= SMALL_CONTEXT_WINDOW) {
        ToolLoading::Large
    } else if is_frontier_model(model, provider) {
        ToolLoading::Common
    } else {
        ToolLoading::Rare
    }
}
