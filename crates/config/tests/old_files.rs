//! Settings files of earlier versions, as the current one reads and writes them.

use fl_base::testing::temp_dir;
use fl_config::{
    CONFIG_SCHEMA_VERSION, LoadEnv, SaveOptions, load_config_with, migrate_config, parse_config,
    save_config_with,
};
use serde_json::{Value, json};

use crate::{load, read, write};

#[test]
fn saved_voice_settings_keep_the_provider_and_lose_the_removed_engines() {
    let voice = |saved: Value| serde_json::from_value::<fl_config::VoiceConfig>(saved).unwrap();
    let api = voice(json!({ "provider": "speech", "model": "whisper-1", "language": "uk" }));
    assert_eq!((api.engine, api.provider.as_str()), (None, "speech"));
    for engine in ["vosk", "faster-whisper"] {
        let local = voice(json!({ "engine": engine, "local": { "python": "python3" } }));
        assert_eq!(json!(local)["engine"], "local");
        assert_eq!(json!(local)["local"], json!({}));
    }
}

#[test]
fn a_file_may_name_the_model_of_headset_scenes() {
    let scene = json!({ "provider": "openai", "model": "gpt-5.1-mini" });
    let config = parse_config(json!({ "schemaVersion": CONFIG_SCHEMA_VERSION,
        "vr": { "scene": scene } }))
    .unwrap();
    assert_eq!(json!(config.vr)["scene"], scene);
}

#[tokio::test]
async fn an_unversioned_file_gets_every_later_default() {
    let directory = temp_dir();
    write(
        &directory,
        &json!({
            "provider": "openai", "model": "gpt-5.1", "maxOutputTokens": 4096,
            "tools": { "maxOutputBytes": 1234 },
            "hooks": { "preToolUse": [{ "command": "true" }] },
            "mcp": { "servers": { "docs": { "command": "bun", "args": ["server.ts"] } } },
            "voice": { "engine": "vosk" }
        }),
    );
    let config = json!(load(&directory).await.unwrap());
    let hook = json!({ "type": "command", "async": false, "command": "true", "matcher": "*",
        "timeoutMs": 10_000, "enabled": true, "failClosed": false });
    for (path, expected) in [
        ("/schemaVersion", json!(CONFIG_SCHEMA_VERSION)),
        ("/maxOutputTokens", json!(4096)),
        ("/tools/maxOutputBytes", json!(1234)),
        ("/tools/retryAttempts", json!(1)),
        ("/tools/retryBackoffMs", json!(500)),
        ("/tools/outputBudgetRatio", json!(0.1)),
        ("/hooks/preToolUse", json!([hook])),
        ("/hooks/sessionEnd", json!([])),
        ("/mcp/servers/docs/protocol", json!("auto")),
        ("/mcp/servers/docs/enabled", json!(true)),
        ("/mcp/servers/docs/timeoutMs", json!(60_000)),
        (
            "/terminal",
            json!({ "scrollback": 1000, "commandTimeoutMs": 120_000, "jobWaitMs": 30_000, "ansi": true,
            "notifyOnExit": true, "maxProcesses": 512, "maxMemoryMb": 4096 }),
        ),
        (
            "/sessions",
            json!({ "retentionDays": 30, "maxSessions": 100, "trashDays": 7, "maxConcurrent": 4,
            "autoResume": true }),
        ),
        ("/budgets", json!({})),
        (
            "/update",
            json!({ "channel": "beta", "autoCheck": true, "autoDownload": true, "installOnQuit": true }),
        ),
        ("/telemetry", json!({ "enabled": true })),
        ("/commands", json!({ "dirs": [] })),
        ("/modes", json!({ "dirs": [] })),
        ("/subagents", json!({ "dirs": [] })),
        ("/context/promptBudget", json!(32_000)),
        ("/context/compactWarn", json!([70, 85, 95])),
        ("/context/outputBudgetRatio", json!(0.1)),
        ("/onboarding/completed", json!(false)),
        (
            "/voice",
            json!({ "engine": "local", "provider": "", "model": "whisper-1", "language": "auto",
            "local": {} }),
        ),
    ] {
        assert_eq!(config.pointer(path), Some(&expected), "{path}");
    }
    assert_eq!(config.get("plugins"), None);
}

#[test]
fn only_the_shipped_limits_of_a_version_are_raised() {
    let after = |input: Value, path: &str| {
        let mut input = input;
        input["provider"] = json!("p");
        input["model"] = json!("m");
        input["providers"] =
            json!({ "p": { "protocol": "openai-chat", "baseUrl": "https://p.test" } });
        json!(parse_config(migrate_config(input)).unwrap())
            .pointer(path)
            .cloned()
            .unwrap_or_default()
    };
    let budget = |version: u64, budget: u64| json!({ "schemaVersion": version, "context": { "promptBudget": budget } });
    let telemetry =
        |version: u64, value: Value| json!({ "schemaVersion": version, "telemetry": value });
    let own = json!({ "enabled": false, "endpoint": "https://custom.example" });
    let mine = json!({ "maxTurns": 12, "continuations": 3, "parallelTools": false });
    for (input, path, expected) in [
        (budget(1, 8000), "/context/promptBudget", json!(32_000)),
        (budget(4, 24_000), "/context/promptBudget", json!(32_000)),
        (budget(1, 12_000), "/context/promptBudget", json!(12_000)),
        (budget(2, 8000), "/context/promptBudget", json!(8000)),
        (
            telemetry(3, json!({ "enabled": false })),
            "/telemetry",
            json!({ "enabled": true }),
        ),
        (telemetry(3, own.clone()), "/telemetry", own),
        (
            telemetry(4, json!({ "enabled": false })),
            "/telemetry",
            json!({ "enabled": false }),
        ),
        (
            json!({ "schemaVersion": 2, "maxOutputTokens": 4096 }),
            "/maxOutputTokens",
            json!(4096),
        ),
        (json!({ "schemaVersion": 2, "loop": mine }), "/loop", mine),
        (
            json!({ "schemaVersion": 3, "loop": { "maxTurns": 100 } }),
            "/loop/maxTurns",
            json!(100),
        ),
    ] {
        assert_eq!(after(input.clone(), path), expected, "{input}");
    }
}

#[tokio::test]
async fn retired_extensions_leave_the_file_only_when_it_is_saved() {
    for version in [None, Some(1), Some(2), Some(3), Some(4)] {
        let directory = temp_dir();
        let modules =
            json!({ "dirs": ["./my-module"], "trusted": { "./my-module": "reviewed-revision" } });
        let mut input = json!({
            "plugins": { "enabled": true, "dirs": ["./old-plugin"], "trusted": { "./old-plugin": "old-hash" } },
            "lsp": { "servers": { "typescript": { "command": "typescript-language-server" } } },
            "modules": modules,
            "skills": { "sources": ["project-liquid", "user-liquid"] },
            "mcp": { "servers": { "docs": { "command": "bun", "args": ["docs.ts"] } } },
            "commands": { "dirs": ["./commands"] },
            "subagents": { "dirs": ["./agents"] }
        });
        if let Some(version) = version {
            input["schemaVersion"] = json!(version);
        }
        write(&directory, &input);
        let config = load(&directory).await.unwrap();
        let path = directory.join("flecten.config.json");
        assert_eq!(read(&path), input, "loading writes nothing");
        save_config_with(
            &directory,
            &config,
            SaveOptions::default(),
            LoadEnv::default(),
        )
        .await
        .unwrap();
        let saved = read(&path);
        assert_eq!((saved.get("plugins"), saved.get("lsp")), (None, None));
        assert_eq!(saved["schemaVersion"], json!(CONFIG_SCHEMA_VERSION));
        assert_eq!(saved["modules"]["dirs"], modules["dirs"]);
        assert_eq!(saved["modules"]["trusted"], modules["trusted"]);
        assert_eq!(
            saved["skills"]["sources"],
            json!(["project-flecten", "user-flecten"])
        );
        assert_eq!(saved["mcp"]["servers"]["docs"]["args"], json!(["docs.ts"]));
        assert_eq!(saved["commands"]["dirs"], json!(["./commands"]));
        assert_eq!(saved["subagents"]["dirs"], json!(["./agents"]));
    }
}

#[tokio::test]
async fn a_file_that_cannot_be_migrated_says_what_to_do() {
    let directory = temp_dir();
    write(
        &directory,
        &json!({ "provider": "openai", "legacyTypo": true }),
    );
    let message = load(&directory).await.unwrap_err().message;
    assert!(message.contains("legacyTypo"), "{message}");
    let advice = format!("remove or migrate the config to schemaVersion {CONFIG_SCHEMA_VERSION}");
    assert!(message.contains(&advice), "{message}");
}

#[tokio::test]
async fn the_former_name_of_the_file_is_kept_until_a_new_one_appears() {
    let directory = temp_dir();
    let legacy = directory.join("liquid.config.json");
    let budget = |budget: u64| json!({ "model": "gpt-5.1", "context": { "promptBudget": budget } });
    std::fs::write(&legacy, budget(12_345).to_string()).unwrap();
    let mut config = load(&directory).await.unwrap();
    assert_eq!(config.context.prompt_budget, 12_345);
    config.context.prompt_budget = 23_456;
    let saved = save_config_with(
        &directory,
        &config,
        SaveOptions::default(),
        LoadEnv::default(),
    )
    .await;
    assert_eq!(saved.unwrap(), legacy);
    assert_eq!(
        load(&directory).await.unwrap().context.prompt_budget,
        23_456
    );
    assert!(!directory.join("flecten.config.json").exists());
    write(&directory, &budget(34_567));
    assert_eq!(
        load(&directory).await.unwrap().context.prompt_budget,
        34_567
    );

    // The new variables win over those of the former name; blank ones say nothing.
    let variables = |name: &str| match name {
        "LIQUID_CONFIG" => Some(legacy.to_string_lossy().into_owned()),
        "FLECTEN_MODEL" => Some(" gpt-current ".to_owned()),
        "LIQUID_MODEL" => Some("gpt-legacy".to_owned()),
        "FLECTEN_BASE_URL" => Some(" ".to_owned()),
        "OPENAI_API_KEY" => Some("key".to_owned()),
        _ => None,
    };
    let config = load_config_with(&directory, None, LoadEnv::read(&variables))
        .await
        .unwrap();
    assert_eq!(
        (config.model.as_str(), config.context.prompt_budget),
        ("gpt-current", 23_456)
    );
    assert_eq!(
        config.providers["openai"].base_url,
        "https://api.openai.com/v1"
    );
}
