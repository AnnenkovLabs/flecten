use fl_app_config::{
    SECRET_MASK, config_secrets, draft_provider_config, merge_secrets, provider_view, sanitize,
};
use fl_config::HarnessConfig;
use serde_json::json;

use crate::support::{config, secret_config};

const HIDDEN: [&str; 9] = [
    "sk-test-secret-key",
    "header-secret",
    "sk-model-secret",
    "variant-secret",
    "mcp-secret-value",
    "mcp-header-secret",
    "hook-secret-a",
    "ghp_abcdefghijklmnopqrst",
    "/bin/echo",
];

#[test]
fn the_screen_gets_no_secret_and_saving_restores_every_one() {
    let config = secret_config();
    let safe = sanitize(&config);
    let text = serde_json::to_string(&safe).unwrap_or_default();
    for secret in HIDDEN {
        assert!(!text.contains(secret), "{secret} reaches the screen");
    }
    let mut edited = safe.clone();
    if let Some(auth) = edited
        .providers
        .get_mut("test")
        .and_then(|p| p.auth.as_mut())
    {
        auth.args = vec!["plain".into()];
    }
    let restored = merge_secrets(&edited, &config, &[]).expect("merge");
    assert_eq!(restored.providers, config.providers);
    assert_eq!(restored.mcp, config.mcp);
    assert_eq!(restored.hooks, config.hooks);
    assert!(
        config_secrets(&config)
            .iter()
            .any(|s| s == "Bearer variant-secret")
    );
}

#[test]
fn a_saved_secret_never_follows_a_new_address() {
    let config = secret_config();
    let mut moved = sanitize(&config);
    moved.providers["test"].base_url = "https://elsewhere.test/v1".into();
    let error = merge_secrets(&moved, &config, &[]).expect_err("refused");
    assert!(error.message.contains("masked"), "{}", error.message);

    let mut other = sanitize(&config);
    other.providers["test"].auth.as_mut().expect("auth").command = "/bin/other".into();
    let error = merge_secrets(&other, &config, &[])
        .expect_err("refused")
        .message;
    assert!(error.contains("re-enter auth command arguments"), "{error}");

    let mut added = sanitize(&config);
    let ghost = added.providers["test"].clone();
    added.providers.insert("ghost".into(), ghost);
    let error = merge_secrets(&added, &config, &[])
        .expect_err("refused")
        .message;
    assert!(error.contains("masked"), "{error}");
}

#[test]
fn what_the_provider_said_about_its_models_hides_headers_too() {
    let mut config = secret_config();
    let provider = &mut config.providers["test"];
    let mut models = provider.models.clone();
    let only = json!({ "headers": { "Authorization": "baseline-secret" } });
    models.insert(
        "only".into(),
        serde_json::from_value(only).expect("a model"),
    );
    provider.model_metadata_baseline = Some(models);
    let safe = sanitize(&config);
    let text = serde_json::to_string(&safe).unwrap_or_default();
    assert!(!text.contains("sk-model-secret") && !text.contains("baseline-secret"));
    let restored = merge_secrets(&safe, &config, &[]).expect("merge");
    assert_eq!(restored.providers, config.providers);
    assert!(
        config_secrets(&config)
            .iter()
            .any(|secret| secret == "baseline-secret")
    );
}

#[test]
fn the_key_of_a_search_service_is_kept_until_it_is_cleared() {
    let config = config(
        json!({ "webSearch": { "provider": "exa", "providers": { "exa": {
        "baseUrl": "https://search.test", "apiKey": "exa-secret",
        "headers": { "Authorization": "Bearer search-header" } } } } }),
    );
    let shown = sanitize(&config);
    let text = json!(shown.web_search).to_string();
    assert!(
        !text.contains("exa-secret") && !text.contains("search-header"),
        "{text}"
    );
    let secrets = config_secrets(&config);
    for secret in ["exa-secret", "Bearer search-header"] {
        assert!(secrets.iter().any(|known| known == secret), "{secret}");
    }
    let key = |clear: &[String]| {
        let merged = merge_secrets(&shown, &config, clear).expect("merge");
        merged
            .web_search
            .unwrap()
            .providers
            .values()
            .next()
            .unwrap()
            .api_key
            .clone()
    };
    assert_eq!(key(&[]).as_deref(), Some("exa-secret"));
    assert_eq!(key(&["web-search:exa".to_owned()]), None);
}

#[test]
fn deleting_one_hook_keeps_the_secrets_of_the_next() {
    let config = secret_config();
    let mut edited = sanitize(&config);
    edited.hooks.stop.remove(0);
    edited.providers["test"].auth = None;
    let restored = merge_secrets(&edited, &config, &[]).expect("merge");
    assert_eq!(restored.hooks.stop, config.hooks.stop[1..]);
}

#[test]
fn a_draft_reuses_saved_secrets_only_at_the_same_address() {
    let config = secret_config();
    let draft = |address: &str| {
        let input = json!({ "protocol": "openai-chat", "baseUrl": address,
            "apiKey": SECRET_MASK, "headers": { "Authorization": SECRET_MASK } });
        draft_provider_config(input, &config, Some("test"))
    };
    let same = draft("https://example.test/v1/").expect("same address");
    assert_eq!(same.api_key.as_deref(), Some("sk-test-secret-key"));
    assert_eq!(same.headers["Authorization"], "Bearer header-secret");
    assert!(draft("https://elsewhere.test/v1").is_err());
    let command = json!({ "protocol": "openai-chat", "baseUrl": "https://example.test/v1",
        "auth": { "command": "/bin/sh" } });
    assert!(draft_provider_config(command, &config, Some("test")).is_err());

    for (address, field, value, reason) in [
        (
            "https://evil.test/v1",
            "apiKeyEnv",
            json!("OPENAI_API_KEY"),
            "apiKeyEnv",
        ),
        (
            "https://example.test/v1",
            "apiKeyEnv",
            json!("AWS_SECRET_ACCESS_KEY"),
            "apiKeyEnv",
        ),
        (
            "https://example.test/v1",
            "proxy",
            json!("http://127.0.0.1:9999"),
            "baseUrl or proxy",
        ),
    ] {
        let mut input = json!({ "protocol": "openai-chat", "baseUrl": address,
            "headers": { "Authorization": if field == "proxy" { SECRET_MASK } else { "plain" } } });
        input[field] = value;
        let error = draft_provider_config(input, &config, Some("test"))
            .expect_err(field)
            .message;
        assert!(error.contains(reason), "{error}");
    }
    let plain = json!({ "protocol": "openai-chat", "baseUrl": "https://other.test/v1",
        "models": { "test-1": { "variants": { "fast": { "headers": { "X-Tier": "fast" } } } } } });
    let draft = draft_provider_config(plain, &config, Some("test")).expect("plain headers");
    let variants = &json!(draft.models["test-1"])["variants"];
    assert_eq!(variants["fast"]["headers"], json!({ "X-Tier": "fast" }));
}

#[test]
fn the_provider_list_masks_model_headers() {
    let config = secret_config();
    let view = provider_view("test", &config.providers["test"], true, "other");
    let text = serde_json::to_string(&view).unwrap_or_default();
    for secret in HIDDEN {
        assert!(!text.contains(secret), "{secret} reaches the screen");
    }
    assert!(view.models.contains_key("other"));
}

#[test]
fn the_key_of_an_image_service_stays_with_its_address() {
    let config = config(json!({ "images": { "services": { "studio": {
        "name": "Studio", "protocol": "openai-images", "baseUrl": "https://images.test/v1",
        "apiKey": "studio-secret" } } } }));
    let shown = sanitize(&config);
    assert!(!json!(shown.images).to_string().contains("studio-secret"));
    let key = |edited: &HarnessConfig, clear: &[String]| {
        merge_secrets(edited, &config, clear)
            .map(|merged| merged.images.unwrap().services["studio"].api_key.clone())
    };
    assert_eq!(key(&shown, &[]).unwrap().as_deref(), Some("studio-secret"));
    assert_eq!(key(&shown, &["images:studio".to_owned()]).unwrap(), None);
    let mut moved = shown;
    let service = moved
        .images
        .as_mut()
        .unwrap()
        .services
        .get_mut("studio")
        .unwrap();
    service.base_url = Some("https://other.test".into());
    service.api_key = None;
    assert_eq!(key(&moved, &[]).unwrap(), None);
    let service = moved
        .images
        .as_mut()
        .unwrap()
        .services
        .get_mut("studio")
        .unwrap();
    service.api_key = Some(SECRET_MASK.into());
    let error = key(&moved, &[]).unwrap_err().message;
    assert!(error.contains("enter the API key again"), "{error}");
}

#[test]
fn an_ordinary_word_of_the_settings_is_no_secret() {
    let config = config(json!({
        "mcp": { "servers": { "one": {
            "command": "run",
            "env": {
                "LOG_LEVEL": "info", "ROOT": "/home/ann/projects/site2",
                "GITHUB_TOKEN": "short-one", "SESSION": "a8f3c1d97be24410",
            },
        } } },
    }));
    let secrets = config_secrets(&config);
    assert_eq!(secrets, ["short-one", "a8f3c1d97be24410"]);
}
