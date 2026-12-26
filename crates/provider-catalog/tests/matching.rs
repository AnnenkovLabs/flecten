use fl_config::{ModelConfig, Protocol};
use fl_provider_catalog::{CatalogProvider, find_catalog_model, find_model};
use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::support::{catalog_lock, write_cache};

fn catalog(value: Value) -> IndexMap<String, CatalogProvider> {
    let providers = value.as_object().expect("object").clone();
    providers
        .into_iter()
        .map(|(id, models)| {
            let provider = CatalogProvider {
                id: id.clone(),
                name: id.clone(),
                protocol: Protocol::OpenaiChat,
                base_url: format!("https://{id}.example/v1"),
                protocol_base_urls: None,
                api_key_env: None,
                models: serde_json::from_value(models).expect("models"),
                source: "models.dev".to_owned(),
            };
            (id, provider)
        })
        .collect()
}

/// The context window of the model that `id` finds; every fixture has its own.
fn window(providers: &Value, id: &str, base_url: Option<&str>) -> Option<u64> {
    context(find_model(&catalog(providers.clone()), id, base_url))
}

fn context(found: Option<ModelConfig>) -> Option<u64> {
    found.and_then(|model| model.context)
}

#[test]
fn versions_stay_apart_and_relay_spellings_meet() {
    let providers = catalog(json!({"deepseek": {"deepseek-v4.1-flash-1017": {"context": 1000}}}));
    for id in [
        "DeepSeek-AI/DeepSeek_V4_1_Flash_1017",
        "mango/deepseek-v4.1-flash-1017-uncensored",
        "relay/deepseek-flash-v4.1-1017",
    ] {
        assert_eq!(
            context(find_model(&providers, id, None)),
            Some(1000),
            "{id}"
        );
    }
    for id in [
        "deepseek-v4.2-flash-1017",
        "deepseek-v41-flash-1017",
        "deepseek",
    ] {
        assert_eq!(find_model(&providers, id, None), None, "{id}");
    }
}

#[test]
fn the_connected_endpoint_wins_and_disagreement_stays_unknown() {
    let providers = catalog(json!({
        "a": {"author/model": {"context": 32}},
        "b": {"other/model": {"context": 64}},
    }));
    assert_eq!(find_model(&providers, "model", None), None);
    let found = find_model(&providers, "model", Some("https://b.example/v1/"));
    assert_eq!(context(found), Some(64));
}

#[test]
fn a_name_finds_only_its_own_model() {
    let canonical = "deepseek/deepseek-v4.1-flash-1017";
    let two_endpoints = json!({
        "first": {"author/model-v4.1": {"context": 1}},
        "host": {"mango11/model-v4.1": {"context": 2}},
    });
    let host = Some("https://host.example/v1/");
    for (providers, id, base_url, expected) in [
        (
            json!({"a": {"deepseek-v4": {"context": 1}}}),
            "mango11/deepseek-v4.1-flash-1017",
            None,
            None,
        ),
        (
            json!({"a": {"model-v41": {"context": 1}}}),
            "model-v4.1",
            None,
            None,
        ),
        // The whole address wins over a leaf of the same name.
        (
            json!({"a": {"other/model-v4.1": {"context": 1}}, "b": {"author/model-v4.1": {"context": 2}}}),
            "author/model-v4.1",
            None,
            Some(2),
        ),
        (
            json!({"a": {"alias": {"context": 1, "canonicalId": "author/model-v4.1"}}}),
            "author/model-v4.1",
            None,
            Some(1),
        ),
        (
            json!({"a": {"author/model-v4.1": {"context": 1}}}),
            "relay/author/model-v4.1",
            None,
            Some(1),
        ),
        (
            json!({"a": {"author/model": {"context": 1}}, "b": {"other/model": {"context": 2}}}),
            "alias/model",
            None,
            None,
        ),
        (two_endpoints.clone(), "mango11/model-v4.1", host, Some(2)),
        (two_endpoints, "alias/model-v4.1", host, Some(2)),
        // The original provider's entry wins over a relay that names the same model.
        (
            json!({"first": {canonical: {"context": 1, "canonicalId": canonical}},
            "deepseek": {"deepseek-flash": {"context": 2, "canonicalId": canonical}}}),
            "DeepSeek-AI/DeepSeek-V4.1-Flash-1017-Uncensored",
            None,
            Some(2),
        ),
        (
            json!({"relay": {"qwen/qwen3.8-flash": {"context": 1, "canonicalId": "alibaba/qwen3.8-flash"}},
            "alibaba": {"qwen3.8-flash": {"context": 2, "canonicalId": "alibaba/qwen3.8-flash"}}}),
            "community/Qwen3_8-Flash-abliterated",
            None,
            Some(2),
        ),
        (
            json!({"deepseek": {"deepseek-v4.1-flash-1017": {"context": 1}},
            "host": {"community/deepseek-v4.1-flash-1017-uncensored": {"context": 2}}}),
            "community/deepseek-v4.1-flash-1017-uncensored",
            host,
            Some(2),
        ),
    ] {
        assert_eq!(
            window(&providers, id, base_url),
            expected,
            "{id} in {providers}"
        );
    }
    // Among equal entries the one with the name that was asked for wins.
    let named = |name: &str| json!({"name": name, "context": 1, "canonicalId": canonical});
    let providers = catalog(json!({"deepseek": {
        "deepseek-v4-flash-vision-exp": named("DeepSeek V4 Flash Vision Exp"),
        "deepseek-flash": named("DeepSeek V4.1 Flash 1017"),
    }}));
    let found = find_model(&providers, "mango11/deepseek-v4.1-flash-1017", None).expect("a model");
    assert_eq!(found.name.as_deref(), Some("DeepSeek V4.1 Flash 1017"));
}

#[test]
fn derivatives_keep_the_limits_of_the_same_checkpoint_only() {
    let providers = json!({
        "deepseek": {"deepseek-v4.1-flash-1017": {"context": 1}, "deepseek-r1-0528": {"context": 2},
            "deepseek-r1-distill-qwen-32b": {"context": 3}},
        "alibaba": {"qwen3-coder-480b-a35b-2507": {"context": 4}},
    });
    for id in [
        "community/UncensoredDeepSeek-V4.1-Flash-1017",
        "community/DeepSeek-V4.1-Abliterated-Flash-1017",
        "community/DeepSeek-V4.1-FlashUncensored-1017-abliterated",
    ] {
        assert_eq!(
            window(&providers, id, Some("https://unknown.example/v1")),
            Some(1),
            "{id}"
        );
    }
    for id in [
        "community/DeepSeek-V4.2-Flash-1017-uncensored",
        "community/DeepSeek-V4.1-Flash-1018-uncensored",
        "community/DeepSeek-R1-0529-abliterated",
        "community/DeepSeek-R1-abliterated",
        "community/DeepSeek-R1-Distill-Qwen-70B-uncensored",
        "community/DeepSeek-R1-Distill-Llama-32B-uncensored",
        "community/DeepSeek-R1-Qwen-32B-uncensored",
        "community/Qwen3-Coder-480B-A35B-2508-uncensored",
        "community/Qwen3-Coder-480B-A3B-2507-uncensored",
    ] {
        assert_eq!(window(&providers, id, None), None, "{id}");
    }
}

#[test]
fn only_a_tier_may_stand_on_the_other_side_of_the_version() {
    for (id, alias) in [
        ("gemini-3.8-flash", "Gemini Flash 3.8"),
        ("gemini-3.8-flash", "~google/Gemini_Flash_3_8"),
        (
            "gemini-3.1-flash-lite-preview",
            "gemini-flash-lite-3.1-preview",
        ),
        ("gemini-3.1-flash-lite", "gemini-flash-3.1-lite"),
        ("claude-sonnet-4-5-20250929", "claude-4.5-sonnet-20250929"),
        ("gpt-5.4-mini", "GPT Mini 5.4"),
        ("qwen3.8-flash", "qwen-flash-3.8"),
        (
            "deepseek-v4.1-flash-1017",
            "relay/deepseek-flash-v4.1-1017-uncensored",
        ),
        ("glm-5.3-flash", "glm-flash-5.3"),
        ("kimi-k3.1-pro", "kimi-pro-k3.1"),
    ] {
        for (known, asked) in [(id, alias), (alias, id)] {
            let providers = json!({"relay": {known: {"context": 1}}});
            assert_eq!(
                window(&providers, asked, None),
                Some(1),
                "{asked} in {known}"
            );
        }
    }
    let providers = json!({
        "google": {"gemini-3.8-flash": {"context": 1}},
        "relay": {"custom-3.8-flash": {"context": 2}, "claude-sonnet-4-5-20250929": {"context": 3},
            "gemini-3.1-pro-preview": {"context": 4}, "deepseek-v4.1-flash-1017": {"context": 5},
            "qwen3-coder-480b-a35b-2507": {"context": 6}},
    });
    for id in [
        "gemini-flash-38",
        "gemini-flash-3.08",
        "gemini-flash-3.7",
        "gemini-flash-8.3",
        "gemini-flash-3.8-preview",
        "gemini-flash-3.8-latest",
        "gemini-flash-3.8-001",
        "gemini-pro-3.8",
        "gemini-flash-lite-3.8",
        "gemini-flash-3.8-lite",
        "gemini-pro-3.1",
        "flash-gemini-3.8",
        "gemini-3-flash-8",
        "gemini-flash-3.8:free",
        "custom-flash-3.8",
        "claude-4.5-sonnet",
        "claude-4.5-sonnet-20250928",
        "deepseek-flash-v4.1-1018",
        "qwen-coder-3-480b-a3b-2507",
        "qwen-coder-3-a35b-480b-2507",
        "anthropic/gemini-flash-3.8",
    ] {
        assert_eq!(window(&providers, id, None), None, "{id}");
    }
}

#[test]
fn an_exact_name_goes_before_a_reordered_one_and_a_conflict_stays_unknown() {
    let id = "gemini-flash-3.8";
    let google = json!({"alias": {"canonicalId": "google/gemini-3.8-flash", "context": 1}});
    let relay = json!({"google/gemini-3.8-flash": {"context": 2}});
    let all = json!({"google": google, "a": relay, "b": {id: {"context": 3}}});
    let without_exact = json!({"google": google, "a": relay});
    let canonical = json!({"google": google, "c": {"c": {"context": 4, "canonicalId": "google/gemini-flash-3.8"}}});
    let a = Some("https://a.example/v1/");
    for (providers, id, base_url, expected) in [
        (&all, id, a, Some(3)),
        (&without_exact, id, a, Some(2)),
        (&all, id, Some("https://b.example/v1"), Some(3)),
        (&all, id, None, Some(3)),
        (
            &without_exact,
            "relay/google/gemini-flash-3.8",
            None,
            Some(1),
        ),
        (
            &canonical,
            "google/gemini-flash-3.8",
            Some("https://google.example/v1"),
            Some(4),
        ),
    ] {
        assert_eq!(
            window(providers, id, base_url),
            expected,
            "{id} at {base_url:?} in {providers}"
        );
    }

    let one = json!({"context": 1000, "tools": true, "cost": {"input": 1, "output": 2}});
    for (key, value) in [
        ("context", json!(512)),
        ("tools", json!(false)),
        ("cost", json!({"input": 1, "output": 3})),
    ] {
        let mut other = one.clone();
        other[key] = value;
        let models =
            json!({"a": {"gemini-3.8-flash": one}, "b": {"google/gemini-3.8-flash": other}});
        let mut providers = catalog(models);
        assert_eq!(find_model(&providers, id, None), None, "{key}");
        providers.extend(catalog(json!({"google": {"gemini-3.8-flash": one}})));
        providers["b"].base_url = providers["a"].base_url.clone();
        let url = providers["a"].base_url.clone();
        assert_eq!(
            find_model(&providers, id, Some(&url)),
            None,
            "{key} at one endpoint"
        );
    }

    // Two entries of one endpoint that disagree leave only an exact name elsewhere.
    let mut providers = catalog(
        json!({"a": {id: {"context": 32}}, "b": {id: {"context": 64}}, "google": {id: {"context": 1}}}),
    );
    providers["b"].base_url = providers["a"].base_url.clone();
    let url = providers["a"].base_url.clone();
    assert_eq!(context(find_model(&providers, id, Some(&url))), Some(1));
    providers["google"].models =
        serde_json::from_value(json!({"gemini-3.8-flash": {"context": 1}})).expect("models");
    assert_eq!(find_model(&providers, id, Some(&url)), None);
}

#[tokio::test]
async fn paths_of_one_host_are_apart_and_the_second_catalog_answers_for_the_first() {
    let mut providers =
        catalog(json!({"first": {"model": {"context": 1}}, "second": {"model": {"context": 2}}}));
    providers["first"].base_url = "https://relay.example/team-a/v1".to_owned();
    providers["second"].base_url = "https://relay.example/team-b/v1".to_owned();
    let found = find_model(&providers, "model", Some("https://relay.example/team-b/v1"));
    assert_eq!(context(found), Some(2));

    let _turn = catalog_lock().await;
    let directory = fl_base::testing::temp_dir();
    let old = json!({"old": {"api": "https://old.example/v1",
        "models": {"model-v4": {"limit": {"context": 128_000, "output": 8192}}}}});
    write_cache(&directory, "models-dev.json", &old.to_string());
    let one = json!({"author/model-v4.1": {"context": 1_000_000, "output": 64_000}});
    write_cache(&directory, "agent-one.json", &one.to_string());
    let found = find_catalog_model(&directory, "relay/model-v4.1", None).await;
    assert_eq!(
        json!(found),
        json!({"context": 1_000_000, "output": 64_000})
    );
}
