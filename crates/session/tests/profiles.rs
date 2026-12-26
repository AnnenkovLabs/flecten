//! What the harness knows of a model.

use fl_base::testing::temp_dir;
use fl_events::prompt_stamp::HarnessArchetype as Archetype;
use fl_ports::ToolLoading;
use fl_session::{
    CalibratedModelProfile, EditFormat, ModelFamily, SMALL_CONTEXT_WINDOW,
    calibrated_profiles_path, compile_model_profile, is_frontier_model, load_calibrated_profile,
    save_calibrated_profile, tools_wait_up_to,
};

#[test]
fn a_family_decides_how_a_model_is_led_and_edits() {
    for (model, provider, family, archetype, edit) in [
        (
            "gpt-6-astra",
            "openai",
            ModelFamily::OpenaiCodex,
            Archetype::FrontierMinimal,
            EditFormat::ApplyPatch,
        ),
        (
            "claude-opus-5",
            "anthropic",
            ModelFamily::Anthropic,
            Archetype::FrontierMinimal,
            EditFormat::Edit,
        ),
        (
            "claude-haiku-4-5",
            "anthropic",
            ModelFamily::Anthropic,
            Archetype::GuidedSmall,
            EditFormat::Edit,
        ),
        (
            "deepseek-v3.2",
            "deepseek",
            ModelFamily::Deepseek,
            Archetype::StructuredOpen,
            EditFormat::Edit,
        ),
        (
            "glm-5.3",
            "zhipu",
            ModelFamily::GlmKimi,
            Archetype::StructuredOpen,
            EditFormat::Hashline,
        ),
        (
            "qwen3-32b",
            "ollama",
            ModelFamily::OpenWeight,
            Archetype::GuidedSmall,
            EditFormat::Hashline,
        ),
        (
            "gemma-3-27b",
            "openrouter",
            ModelFamily::Generic,
            Archetype::GuidedSmall,
            EditFormat::Edit,
        ),
        (
            "llama-2-13b",
            "openrouter",
            ModelFamily::OpenWeight,
            Archetype::GuidedSmall,
            EditFormat::Hashline,
        ),
        (
            "devstral-2-123b",
            "mistral",
            ModelFamily::Generic,
            Archetype::StructuredOpen,
            EditFormat::Edit,
        ),
    ] {
        let profile = compile_model_profile(model, Some(provider));
        assert_eq!(profile.family, family, "{model}");
        assert_eq!(profile.archetype, archetype, "{model}");
        assert_eq!(profile.edit_format, edit, "{model}");
        assert_ne!(profile.python_edit_format, EditFormat::Hashline, "{model}");
    }
    for (model, edit) in [
        ("openai/gpt-5-codex", EditFormat::ApplyPatch),
        ("codex-mini-latest", EditFormat::ApplyPatch),
        ("gemini-2.5-pro", EditFormat::Edit),
        ("gpt-4o", EditFormat::Edit),
    ] {
        assert_eq!(
            compile_model_profile(model, None).edit_format,
            edit,
            "{model}"
        );
    }
    assert!(is_frontier_model("claude-opus-5", Some("anthropic")));
}

#[test]
fn more_tools_wait_for_frontier_models_and_most_for_small_windows() {
    let wait = |model, provider, window| tools_wait_up_to(model, Some(provider), Some(window));
    assert_eq!(
        wait("llama-3", "local", SMALL_CONTEXT_WINDOW),
        ToolLoading::Large
    );
    assert_eq!(wait("llama-3", "local", 128_000), ToolLoading::Rare);
    assert_eq!(
        wait("claude-opus-5", "anthropic", 200_000),
        ToolLoading::Common
    );
}

fn measured(model: &str, provider: Option<&str>) -> CalibratedModelProfile {
    CalibratedModelProfile {
        model: model.into(),
        provider: provider.map(str::to_owned),
        archetype: Archetype::GuidedSmall,
        edit_format: EditFormat::ApplyPatch,
        python_edit_format: EditFormat::Edit,
        calibrated_at: "2026-12-25T00:00:00.000Z".into(),
    }
}

#[test]
fn a_measured_profile_is_kept_beside_the_others() {
    let dir = temp_dir();
    let state = dir.to_string_lossy().into_owned();
    let load = |model, provider| load_calibrated_profile(model, provider, Some(&state));
    assert_eq!(load("model-x", Some("p")), None);
    let (one, two) = (measured("model-x", Some("p")), measured("model-y", None));
    save_calibrated_profile(&one, Some(&state)).unwrap();
    save_calibrated_profile(&two, Some(&state)).unwrap();
    assert_eq!(load("Model-X", Some("P")), Some(one));
    assert_eq!(load("model-y", Some("any")), Some(two));
    assert_eq!(load("model-x", Some("other")), None);
}

#[test]
fn a_file_that_cannot_be_read_is_not_written_over() {
    let dir = temp_dir();
    let state = dir.to_string_lossy().into_owned();
    let path = calibrated_profiles_path(Some(&state));
    std::fs::write(&path, "{ broken").unwrap();
    let error = save_calibrated_profile(&measured("model-x", None), Some(&state)).unwrap_err();
    assert!(
        error.message.contains("are not valid JSON"),
        "{}",
        error.message
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ broken");
}
