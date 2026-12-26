use std::collections::HashMap;

use fl_app_config::{
    config_with_access_mode, mark_model_families, parse_provider_test_command,
    parse_web_search_test_command, provider_view, reconcile_provider_models,
};
use fl_base::json::JsonObject;
use fl_config::{HarnessConfig, PermissionPolicy};
use serde_json::{Value, json};

use crate::support::config;

fn object(value: Value) -> JsonObject {
    value.as_object().cloned().unwrap_or_default()
}

#[test]
fn removed_models_leave_no_reference_behind() {
    let choice = json!({ "provider": "p", "model": "gone" });
    let mut settings = config(json!({
        "useDefaults": false, "provider": "p", "model": "gone", "variant": "high",
        "providers": { "p": { "protocol": "openai-chat", "baseUrl": "https://p.test",
            "models": { "off": { "disabled": true }, "kept": {} } } },
        "conversation": { "talker": choice, "worker": { "provider": "p", "model": "kept", "variant": "x" } },
        "subagents": { "models": { "scout": choice } },
        "vision": { "model": "gone" },
        "translation": { "enabled": true, "provider": "p", "model": "gone" },
        "failover": { "enabled": true, "providers": [choice] }
    }));
    let warnings = reconcile_provider_models(&mut settings, "p");
    assert_eq!(settings.model, "kept");
    assert_eq!(settings.variant, None);
    assert!(settings.conversation.talker.is_none());
    assert_eq!(settings.conversation.worker.and_then(|w| w.variant), None);
    assert!(settings.subagents.models.is_some_and(|m| m.is_empty()));
    assert!(settings.vision.is_some_and(|v| v.model.is_empty()));
    assert!(
        settings
            .translation
            .is_some_and(|t| !t.enabled && t.model.is_empty())
    );
    assert!(!settings.failover.enabled);
    assert_eq!(warnings.len(), 5);
}

#[test]
fn effort_levels_take_the_limits_of_their_base_within_the_own_window() {
    let settings = config(json!({ "providers": { "p": { "protocol": "openai-chat",
        "baseUrl": "https://p.test", "models": {
            "gpt-x": { "context": 200000, "output": 100000, "tools": true },
            "gpt-x-high": { "context": 50000 },
            "gpt-x-low": {}
        } } } }));
    let mut provider = settings.providers["p"].clone();
    mark_model_families(&mut provider, &HashMap::new());
    let high = &provider.models["gpt-x-high"];
    assert_eq!(high.effort_of.as_deref(), Some("gpt-x"));
    assert_eq!(
        (high.context, high.output, high.tools),
        (Some(50000), None, Some(true))
    );
    assert_eq!(provider.models["gpt-x-low"].output, Some(100000));
    assert_eq!(provider.models["gpt-x"].effort_of, None);
}

#[test]
fn check_commands_accept_only_their_fields() {
    let target = object(json!({ "type": "provider.test", "providerId": "p", "model": "m" }));
    assert_eq!(
        parse_provider_test_command(&target)
            .expect("valid")
            .provider_id
            .as_deref(),
        Some("p")
    );
    for bad in [
        json!({ "model": "m" }),
        json!({ "model": "m", "providerId": "p", "draftToken": "t" }),
        json!({ "model": "m", "providerId": "p", "provider": {} }),
        json!({ "model": " ", "providerId": "p" }),
    ] {
        assert!(parse_provider_test_command(&object(bad)).is_err());
    }
    assert!(parse_web_search_test_command(&object(json!({ "providerId": "nope" }))).is_err());
}

#[test]
fn an_access_mode_changes_only_the_access_fields() {
    let settings = config(json!({
        "model": "mine",
        "permissions": {
            "rules": [{ "action": "write", "policy": "deny", "pathPrefix": "private" }],
            "approvalTimeoutMs": 42_000
        },
        "sandbox": { "readDenyPrefixes": ["confidential"], "envAllowlist": ["PATH"] }
    }));
    for mode in ["agent", "confirm", "full"] {
        let next = json!(config_with_access_mode(&settings, mode).expect(mode));
        let kept = json!(settings);
        for path in [
            "/permissions/rules",
            "/permissions/approvalTimeoutMs",
            "/providers",
            "/sandbox/readDenyPrefixes",
            "/sandbox/envAllowlist",
        ] {
            assert!(kept.pointer(path).is_some(), "{path}");
            assert_eq!(next.pointer(path), kept.pointer(path), "{mode} {path}");
        }
    }
    let full = config_with_access_mode(&settings, "full").expect("full");
    assert_eq!(full.model, "mine");
    assert!(!full.sandbox.enabled);
    assert_eq!(full.permissions.destructive, PermissionPolicy::Allow);
    let agent = config_with_access_mode(&full, "agent").expect("agent");
    assert_eq!(agent.permissions.destructive, PermissionPolicy::Ask);
    assert!(config_with_access_mode(&settings, "root").is_err());
}

#[test]
fn a_lost_twin_model_is_told_and_a_lost_variant_is_dropped_in_silence() {
    let mut settings = config(json!({
        "useDefaults": false, "provider": "p", "model": "main",
        "providers": { "p": { "protocol": "openai-chat", "baseUrl": "https://p.test", "models": {
            "main": { "tools": true },
            "twin-fast": { "tools": true, "variants": { "crisp": { "reasoning": "low" } } } } } },
        "twin": { "model": { "provider": "p", "model": "twin-fast", "variant": "crisp" } }
    }));
    let choice = |settings: &HarnessConfig| {
        let choice = settings.twin.as_ref().and_then(|twin| twin.model.clone());
        choice.map(|choice| (choice.model, choice.variant))
    };
    settings.providers["p"].models["twin-fast"].variants = None;
    assert!(reconcile_provider_models(&mut settings, "p").is_empty());
    assert_eq!(choice(&settings), Some(("twin-fast".to_owned(), None)));
    settings.providers["p"].models.shift_remove("twin-fast");
    let warnings = reconcile_provider_models(&mut settings, "p");
    assert!(
        warnings.len() == 1 && warnings[0].contains("Twin model \"twin-fast\""),
        "{warnings:?}"
    );
    assert_eq!(choice(&settings), None);
}

/// `PATH` stands for a key in the environment, because it is always set.
#[test]
fn the_screen_learns_where_a_key_comes_from_and_never_its_value() {
    let value = std::env::var("PATH").expect("PATH");
    for (variable, source, is_set) in [
        ("PATH", "env", true),
        ("FLECTEN_NO_SUCH_KEY", "stored", true),
    ] {
        let settings = config(json!({ "providers": { "p": { "protocol": "openai-chat",
            "baseUrl": "https://p.test", "apiKeyEnv": variable, "apiKey": "stored-secret" } } }));
        let view = json!(provider_view("p", &settings.providers["p"], false, "m"));
        assert_eq!(
            (&view["keySource"], &view["apiKeySet"]),
            (&json!(source), &json!(is_set))
        );
        let text = view.to_string();
        assert!(
            !text.contains(&value) && !text.contains("stored-secret"),
            "{text}"
        );
    }
}
