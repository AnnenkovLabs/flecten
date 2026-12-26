use fl_proto::access_mode::{AccessMode, access_preset};
use fl_proto::file_preview::format_file_size;
use fl_proto::model_name::format_model_name;
use fl_proto::model_variants::split_effort;
use fl_proto::provider_url::clean_provider_base_url;
use fl_proto::*;
use serde_json::{Value, json};

fn fixtures() -> Value {
    serde_json::from_str(include_str!("fixtures.json")).unwrap()
}

macro_rules! dispatch {
    ($name:expr, $input:expr, $($type:ty),+) => {
        match $name {
            $(n if n == stringify!($type).rsplit("::").next().unwrap().trim() => {
                <$type>::parse($input).map(|v| serde_json::to_value(v).unwrap())
            })+
            other => panic!("no type {other}"),
        }
    };
}

fn parse(name: &str, input: Value) -> Result<Value, Issue> {
    use agent_ui::AgentUiAction;
    use chatgpt::ChatGptState;
    use dictionary::{DictionaryCategory, DictionaryIndex, DictionarySnapshot};
    use fresh_look::Opinion;
    use hooks::HooksConfig;
    use image_generation::ImagesConfig;
    use inline_images::InlineImage;
    use mcp::{McpApp, McpDraft, McpEdit};
    use message_branches::MessageVersion;
    use model_choice::ModelChoice;
    use module_interface::ModulePlacement;
    use module_marketplace::MarketplaceAction;
    use modules::{ModuleChange, ModuleFrameRequest, ModuleState};
    use plan::PlanAnswer;
    use provider_protection::ProviderProtection;
    use question::PendingQuestion;
    use session_state::SessionState;
    use skills::SkillCard;
    use subagents::{ChatPost, SubagentUpdate};
    use summary_interaction::SummaryInteractionPacket;
    use task_progress::TaskProgress;
    use telemetry::TelemetryClientEvent;
    use terminal::IdeTerminalInput;
    use web_search::WebSearchConfig;
    use worker_assignment::{CriterionReport, WorkerAcceptance, WorkerAssignment};
    dispatch!(
        name,
        input,
        AgentUiAction,
        ChatGptState,
        DictionaryCategory,
        DictionaryIndex,
        DictionarySnapshot,
        Opinion,
        HooksConfig,
        ImagesConfig,
        InlineImage,
        McpApp,
        McpDraft,
        McpEdit,
        MessageVersion,
        ModelChoice,
        ModulePlacement,
        MarketplaceAction,
        ModuleChange,
        ModuleFrameRequest,
        ModuleState,
        PlanAnswer,
        ProviderProtection,
        PendingQuestion,
        SessionState,
        SkillCard,
        ChatPost,
        SubagentUpdate,
        SummaryInteractionPacket,
        TaskProgress,
        TelemetryClientEvent,
        IdeTerminalInput,
        WebSearchConfig,
        CriterionReport,
        WorkerAcceptance,
        WorkerAssignment
    )
}

#[test]
fn schemas_accept_reject_and_normalise_alike() {
    let mut wrong = Vec::new();
    for case in fixtures()["schemas"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let got = parse(name, case["input"].clone());
        match (case.get("output"), &got) {
            (Some(want), Ok(got)) if want == got => {}
            (None, Err(_)) => {}
            (want, _) => wrong.push(format!(
                "{name} {}\n want {want:?}\n got {got:?}",
                case["input"]
            )),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn helpers_match_the_reference() {
    let data = fixtures();
    let pairs = |key: &str| data[key].as_array().unwrap().clone();
    for pair in pairs("urls") {
        let got = match clean_provider_base_url(pair[0].as_str().unwrap()) {
            Ok(url) => {
                let mut value =
                    json!({"ok": true, "baseUrl": url.base_url, "changed": url.changed});
                if let Some(hint) = url.hinted_protocol {
                    value["hintedProtocol"] = json!(hint);
                }
                value
            }
            Err(error) => json!({"ok": false, "error": error}),
        };
        assert_eq!(got, pair[1], "{}", pair[0]);
    }
    for pair in pairs("names") {
        assert_eq!(
            format_model_name(pair[0].as_str().unwrap()),
            pair[1].as_str().unwrap(),
            "{}",
            pair[0]
        );
    }
    for pair in pairs("efforts") {
        let got = split_effort(pair[0].as_str().unwrap())
            .map_or(Value::Null, |e| json!({"base": e.base, "effort": e.effort}));
        assert_eq!(got, pair[1], "{}", pair[0]);
    }
    for pair in pairs("sizes") {
        assert_eq!(
            format_file_size(pair[0].as_u64().unwrap()),
            pair[1].as_str().unwrap(),
            "{}",
            pair[0]
        );
    }
    for (windows, modes) in [false, true].into_iter().zip(pairs("access")) {
        for &mode in AccessMode::ALL {
            let preset = access_preset(mode, windows);
            let want = &modes[mode.as_str()];
            assert_eq!(
                serde_json::to_value(preset.permissions).unwrap(),
                want["permissions"]
            );
            assert_eq!(
                serde_json::to_value(preset.sandbox).unwrap(),
                want["sandbox"]
            );
        }
    }
}
