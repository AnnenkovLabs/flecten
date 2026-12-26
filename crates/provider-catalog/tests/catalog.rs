use std::sync::Arc;
use std::time::Duration;

use fl_base::testing::temp_dir;
use fl_provider_catalog::{
    CatalogLoadOptions, CatalogSource, cache_path, catalog_last_error, find_catalog_model,
    find_model, load_agent_one, load_models_dev, parse_agent_one, provider_from_catalog,
    reset_catalog_cache,
};
use serde_json::{Value, json};

use crate::support::{catalog_lock, ok, serve, status, write_cache};

#[tokio::test]
async fn maps_the_models_dev_shape() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    let body = json!({"demo": {
        "api": "https://example.com/v1/", "npm": "@ai-sdk/openai-compatible",
        "env": ["DEMO_KEY"],
        "models": {
            "demo-fast": {
                "reasoning": true,
                "reasoning_options": [{"type": "budget_tokens", "min": -1, "max": 5}],
                "modalities": {"input": ["text", "image"], "output": ["text"]},
                "limit": {"context": 200000, "output": 64000},
                "cost": {"input": 1.25, "output": 10, "cache_read": 0.125},
                "experimental": {"modes": {"fast": {"provider": {"body": {"a": 1}}}}},
            },
            "text-embedding-3": {},
        },
    }});
    write_cache(&dir, "models-dev.json", &body.to_string());
    let catalog = load_models_dev(&dir, CatalogLoadOptions::default()).await;
    let provider = &catalog["demo"];
    assert_eq!(provider.base_url, "https://example.com/v1");
    assert_eq!(provider.api_key_env.as_deref(), Some("DEMO_KEY"));
    assert_eq!(provider.models.len(), 1);
    let model = serde_json::to_value(&provider.models["demo-fast"]).expect("json");
    assert_eq!(model["name"], "Demo Fast");
    assert_eq!(model["reasoningMode"], "budget");
    assert_eq!(model["vision"], true);
    assert_eq!(model["cost"]["cacheRead"], 0.125);
    assert_eq!(model["variants"]["fast"]["body"], json!({"a": 1}));
    assert_eq!(provider_from_catalog(provider).models.len(), 1);
}

#[tokio::test]
async fn a_failed_refresh_keeps_the_cache_and_is_tried_again() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    let cached = json!({"openai": {"models": {"gpt-5": {}}}}).to_string();
    write_cache(&dir, "models-dev.json", &cached);
    let down = serve(Arc::new(|_, _| status(500))).await;
    let up = serve(Arc::new(|_, _| {
        ok(&json!({"openai": {"models": {"gpt-6": {}}}}).to_string())
    }))
    .await;
    let options = |url: &str, later: Duration| CatalogLoadOptions {
        url: Some(url.to_owned()),
        now: Some(fl_base::time::now_ms() + later.as_millis() as i64),
        ..Default::default()
    };
    let day = Duration::from_secs(86_400);
    let stale = load_models_dev(&dir, options(&down, day)).await;
    assert!(stale["openai"].models.contains_key("gpt-5"));
    assert_eq!(
        catalog_last_error(Some(CatalogSource::ModelsDev)).as_deref(),
        Some("catalog models.dev: HTTP 500")
    );
    let soon = day + Duration::from_secs(600);
    let fresh = load_models_dev(&dir, options(&up, soon)).await;
    assert!(fresh["openai"].models.contains_key("gpt-6"));
    assert_eq!(catalog_last_error(None), None);
}

/// An answer that is empty or broken never costs the models that are known already.
#[tokio::test]
async fn a_bad_answer_names_its_fault_and_replaces_nothing() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    let good = |id: &str| {
        json!({"local": {"api": "http://127.0.0.1:1/v1", "npm": "@ai-sdk/openai-compatible",
            "models": {id: {"id": id, "limit": {"context": 32_000}}}}})
        .to_string()
    };
    let twice = json!({"local": {"api": "http://127.0.0.1:1/v1", "npm": "@ai-sdk/openai-compatible",
        "models": {"one": {"id": "same"}, "two": {"id": "same"}}}});
    let base = serve(Arc::new(move |line, _| match line {
        "GET /good" => ok(&good("model-a")),
        "GET /empty" => ok("{}"),
        "GET /invalid" => ok(r#"{"local": 1}"#),
        "GET /twice" => ok(&twice.to_string()),
        _ => status(404),
    }))
    .await;
    let load = |path: &str, dir: &std::path::Path| {
        let options = CatalogLoadOptions {
            url: Some(format!("{base}/{path}")),
            force: true,
            ..Default::default()
        };
        load_models_dev(dir, options)
    };
    load("good", &dir).await;
    for (path, fault) in [
        ("empty", "no models"),
        ("invalid", "schema mismatch"),
        ("twice", "duplicate model id"),
    ] {
        let kept = load(path, &dir).await;
        assert!(kept["local"].models.contains_key("model-a"), "{path}");
        let error = catalog_last_error(Some(CatalogSource::ModelsDev)).expect("an error");
        assert!(error.contains(fault), "{path}: {error}");
        let file = std::fs::read_to_string(cache_path(&dir, "models-dev.json")).expect("a cache");
        assert!(file.contains("model-a"));
        let nothing = temp_dir();
        reset_catalog_cache();
        assert!(load(path, &nothing).await.is_empty(), "{path}");
        reset_catalog_cache();
    }

    // What was fetched is read from the disk by the next start.
    let options = CatalogLoadOptions {
        url: Some(format!("{base}/gone")),
        ..Default::default()
    };
    let again = load_models_dev(&dir, options).await;
    assert!(again["local"].models.contains_key("model-a"));
    assert_eq!(catalog_last_error(None), None);
}

#[tokio::test]
async fn an_empty_page_of_agent_one_keeps_its_models() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    let base = serve(Arc::new(|line, _| match line {
        "GET /list" => ok(r#"{"id":"model-a","limit":{"context":32000,"output":8000}}"#),
        _ => ok(""),
    }))
    .await;
    for path in ["list", "empty"] {
        let options = CatalogLoadOptions {
            url: Some(format!("{base}/{path}")),
            force: true,
            ..Default::default()
        };
        let models = load_agent_one(&dir, options).await;
        assert_eq!(models["model-a"].output, Some(8000), "{path}");
    }
    let file = std::fs::read_to_string(cache_path(&dir, "agent-one.json")).expect("a cache");
    assert!(file.contains("model-a"));
}

/// A budget without a usable minimum is left to the provider and never costs a catalog.
#[tokio::test]
async fn budgets_levels_and_modes_are_read_from_models_dev() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    let budget = |min: i64| json!({"reasoning": true, "reasoning_options": [{"type": "budget_tokens", "min": min, "max": 32768}]});
    let body = json!({
        "nvidia": {"api": "https://integrate.api.nvidia.com/v1",
            "models": {"budget--1": budget(-1), "budget-0": budget(0), "budget-1024": budget(1024)}},
        "commandcode": {"api": "https://api.commandcode.ai/provider/v1", "models": {"command-model": {"tool_call": true}}},
        "demo": {"api": "https://example.com/v1", "npm": "@ai-sdk/openai-compatible", "models": {"demo-fast": {
            "reasoning": true, "reasoning_options": [{"type": "effort", "values": ["low", "high"]}],
            "structured_output": true, "limit": {"context": 200_000, "input": 180_000, "output": 64_000},
            "knowledge": "2024-09-30", "release_date": "2025-11-13",
            "experimental": {"modes": {"fast": {"cost": {"input": 2.5, "output": 20}}}},
        }}},
    });
    write_cache(&dir, "models-dev.json", &body.to_string());
    let catalog = load_models_dev(&dir, CatalogLoadOptions::default()).await;
    let ids: Vec<&str> = catalog.keys().map(String::as_str).collect();
    assert_eq!(ids, ["nvidia", "commandcode", "demo"]);
    assert_eq!(catalog["nvidia"].models.len(), 3);
    for model in catalog["nvidia"].models.values() {
        let model = serde_json::to_value(model).expect("json");
        assert_eq!(model["reasoningMode"], "budget");
        assert_eq!(model.get("reasoningBudget"), None, "{model}");
    }
    let model = serde_json::to_value(&catalog["demo"].models["demo-fast"]).expect("json");
    for (field, value) in [
        ("reasoningLevels", json!(["low", "high"])),
        ("structuredOutput", json!(true)),
        ("input", json!(180_000)),
        ("knowledge", json!("2024-09-30")),
        ("releaseDate", json!("2025-11-13")),
    ] {
        assert_eq!(model[field], value, "{field}");
    }
    assert_eq!(model["variants"]["fast"]["cost"]["input"], 2.5);
}

#[tokio::test]
async fn a_lookup_finds_what_the_whole_catalog_gives() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    let limit = |context: u32| json!({"limit": {"context": context}});
    let named = |id: &str| json!({"canonical_model_id": id, "limit": {"context": 7}});
    let demo = |models: Value| json!({"api": "https://demo.example/v1", "npm": "@ai-sdk/openai-compatible", "models": models});
    let catalog = json!({
        "openai": {"models": {"gpt-5.2": limit(400), "gpt-5.2-mini": limit(200)}},
        "demo": demo(json!({"GPT_5.2": limit(100), "house": named("lab/special-3")})),
        "other": demo(json!({"claude-opus-4.5": limit(300)})),
    });
    write_cache(&dir, "models-dev.json", &catalog.to_string());
    write_cache(
        &dir,
        "agent-one.json",
        r#"{"rare-1": {"context": 50}, "bad": 1}"#,
    );
    let whole = load_models_dev(&dir, CatalogLoadOptions::default()).await;
    let demo_url = Some("https://demo.example/v1");
    let asked = [
        ("openai/gpt-5.2", None),
        ("gpt-5.2", demo_url),
        ("special-3", None),
        ("claude-4.5-opus", None),
        ("gpt-9", None),
    ];
    let expected = asked.map(|(id, url)| find_model(&whole, id, url));
    assert_eq!(expected.iter().flatten().count(), 4);
    drop(whole);
    for ((id, url), expected) in asked.into_iter().zip(expected) {
        assert_eq!(find_catalog_model(&dir, id, url).await, expected, "{id}");
    }
    let rare = find_catalog_model(&dir, "relay/rare-1", None).await;
    assert_eq!(rare.and_then(|model| model.context), Some(50));
}

#[tokio::test]
async fn an_answer_is_kept_until_the_catalog_changes() {
    let _lock = catalog_lock().await;
    let dir = temp_dir();
    let catalog = |context: u32| {
        json!({"openai": {"models": {"gpt-5.2": {"limit": {"context": context}}}}}).to_string()
    };
    write_cache(&dir, "models-dev.json", &catalog(400));
    write_cache(&dir, "agent-one.json", "{}");
    let context = async || {
        let url = Some("https://user:secret@api.example/v1");
        let found = find_catalog_model(&dir, "gpt-5.2", url).await;
        found.and_then(|model| model.context)
    };
    assert_eq!(context().await, Some(400));
    let kept = cache_path(&dir, "models-found.json");
    let text = std::fs::read_to_string(&kept).expect("kept answers");
    assert!(!text.contains("secret"));
    // The time of the catalog file stands there too and may hold the same digits.
    let changed = text.replace("\"context\":400", "\"context\":401");
    assert_ne!(changed, text);
    std::fs::write(&kept, changed).expect("write");
    assert_eq!(context().await, Some(401));
    write_cache(&dir, "models-dev.json", &catalog(50_000));
    assert_eq!(context().await, Some(50_000));
}

fn flight(payload: &str) -> String {
    let quoted = fl_base::json::quote(payload);
    format!("<script>self.__next_f.push([1,{quoted}])</script>")
}

#[test]
fn reads_script_chunks_split_mid_object_and_merges_listings() {
    let provider = json!({"id": "openai", "models": {"gpt-5": {
        "id": "gpt-5", "name": "GPT-5",
        "features": {"reasoning": true, "attachment": true},
        "limit": {"context": 400000, "output": 128000},
    }}})
    .to_string();
    let bare = json!({"id": "gpt-5", "features": {"tool_call": true}, "limit": {"context": 1}});
    let page = [
        flight(&format!("1:[{}", &provider[..40])),
        flight(&format!("{}]\n2:{bare}", &provider[40..])),
        flight("3:{\"id\":\"no-limits\"}"),
        "<script>self.__next_f.push([1,\"unterminated".to_owned(),
    ]
    .join("\n");
    let models = parse_agent_one(&page);
    assert_eq!(models.len(), 1);
    let model = serde_json::to_value(&models["gpt-5"]).expect("json");
    let expected = json!({"name": "GPT-5", "context": 400000, "output": 128000,
        "reasoning": true, "tools": true, "vision": true, "source": "agent-one"});
    assert_eq!(model, expected);
}

#[test]
fn a_model_inside_a_text_is_not_a_model() {
    let note = json!({"id": "note", "text": r#"see {"id":"fake","limit":{"context":1}}"#});
    assert!(parse_agent_one(&flight(&note.to_string())).is_empty());
    let real = parse_agent_one(&flight(r#"{"id":"real","limit":{"context":8192}}"#));
    assert_eq!(real.keys().collect::<Vec<_>>(), ["real"]);
}
