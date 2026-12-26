//! What a settings file may say, as the settings screen and a person's editor write it.

use fl_config::{
    ModelConfig, context_window, default_config, max_output_tokens, model_context, parse_config,
};
use serde_json::{Value, json};

fn base() -> Value {
    json!({
        "provider": "p", "model": "main",
        "providers": { "p": { "protocol": "openai-chat", "baseUrl": "http://127.0.0.1:1/v1", "models": {
            "main": {},
            "fast": { "variants": { "crisp": { "reasoning": "low" } } },
            "no-tools": { "tools": false },
            "off": { "disabled": true }
        } } }
    })
}

fn with(key: &str, value: Value) -> Value {
    let mut input = base();
    input[key] = value;
    input
}

#[test]
fn failover_keeps_its_numbers_and_names_what_is_wrong() {
    let target = json!([{ "provider": "backup", "model": "backup-model" }]);
    let own = json!({ "enabled": true, "providers": target, "retryBudget": 0, "cooldownMs": 1500, "failureThreshold": 2 });
    let config = parse_config(with("failover", own.clone())).unwrap();
    assert_eq!(json!(config.failover), own);
    let shipped = json!({ "enabled": false, "providers": [], "retryBudget": 2, "cooldownMs": 30_000, "failureThreshold": 3 });
    assert_eq!(json!(default_config().failover), shipped);
    // A target that is not configured yet is found out when it is needed.
    let ghost = json!({ "enabled": true, "providers": [{ "provider": "not-configured", "model": "ghost" }] });
    assert_eq!(
        json!(
            parse_config(with("failover", ghost.clone()))
                .unwrap()
                .failover
        )["providers"],
        ghost["providers"]
    );
    assert!(
        parse_config(with(
            "failover",
            json!({ "enabled": false, "providers": [] })
        ))
        .is_ok()
    );

    for (key, value) in [
        ("providers", json!([])),
        ("providers", json!([{ "provider": "", "model": "m" }])),
        ("providers", json!([{ "provider": "p", "model": "" }])),
        ("retryBudget", json!(-1)),
        ("retryBudget", json!(1.5)),
        ("cooldownMs", json!(0)),
        ("failureThreshold", json!(1.5)),
        ("failureThreshold", json!(-2)),
    ] {
        let mut failover = own.clone();
        failover[key] = value.clone();
        let message = parse_config(with("failover", failover))
            .unwrap_err()
            .message;
        assert!(
            message.contains(&format!("failover.{key}")),
            "{value}: {message}"
        );
    }
    let mut input = base();
    input["providers"]["p"]["models"]["main"]["failoverModels"] = json!(["alt"]);
    let config = parse_config(input.clone()).unwrap();
    assert_eq!(
        config.providers["p"].models["main"]
            .failover_models
            .as_deref(),
        Some(&["alt".to_owned()][..])
    );
    input["providers"]["p"]["models"]["main"]["failoverModels"] = json!([""]);
    assert!(parse_config(input).is_err());
}

#[test]
fn a_role_takes_only_a_model_that_can_do_its_work() {
    let choice =
        json!({ "provider": "p", "model": "fast", "reasoning": "low", "variant": "crisp" });
    let config = parse_config(with("twin", json!({ "model": choice }))).unwrap();
    assert_eq!(json!(config.twin)["model"], choice);
    for bad in [
        json!({ "provider": "p", "model": "off" }),
        json!({ "provider": "p", "model": "no-tools" }),
        json!({ "provider": "p", "model": "fast", "variant": "missing" }),
    ] {
        let message = parse_config(with("twin", json!({ "model": bad })))
            .unwrap_err()
            .message;
        assert!(message.contains("twin.model"), "{bad}: {message}");
    }
}

#[test]
fn skill_sources_are_known_names() {
    assert_eq!(default_config().skills.builtin, Some(true));
    let config = parse_config(with("skills", json!({ "builtin": false }))).unwrap();
    assert_eq!(
        (config.skills.builtin, config.skills.sources.is_empty()),
        (Some(false), false)
    );
    let config = parse_config(with("skills", json!({ "sources": [] }))).unwrap();
    assert!(config.skills.sources.is_empty());
    for sources in [json!(["unknown"]), json!(false)] {
        let message = parse_config(with("skills", json!({ "sources": sources })))
            .unwrap_err()
            .message;
        assert!(message.contains("skills.sources"), "{message}");
    }
}

#[test]
fn an_answer_may_be_as_long_as_the_model_allows_and_takes_nothing_from_the_input() {
    let mut config = default_config();
    let (provider, model) = (config.provider.clone(), config.model.clone());
    let limits = ModelConfig {
        context: Some(1_048_576),
        output: Some(943_718),
        ..ModelConfig::default()
    };
    config.providers[&provider].models.insert(model, limits);
    assert_eq!(
        (max_output_tokens(&config), context_window(&config)),
        (943_718, 1_048_576)
    );
    let context = model_context(&config);
    assert_eq!((context.window, context.reserve), (1_048_576, 16_000));
    config.providers[&provider].max_output_tokens = Some(8192);
    assert_eq!(max_output_tokens(&config), 8192);
    config.max_output_tokens = 4096;
    assert_eq!(max_output_tokens(&config), 4096);
}

#[test]
fn the_model_that_describes_images_can_see_and_has_its_variant() {
    let mut input = base();
    input["providers"]["p"]["models"]["eyes"] =
        json!({ "vision": true, "variants": { "careful": {} } });
    let mut check = |vision: Value| {
        input["vision"] = vision;
        parse_config(input.clone())
            .map(|config| json!(config.vision))
            .map_err(|error| error.to_string())
    };
    // Without a model one is picked later, so its variant is not known yet.
    let open = json!({ "provider": "", "model": "", "reasoning": "high", "variant": "careful" });
    assert_eq!(check(open.clone()).unwrap(), open);
    check(json!({ "provider": "p", "model": "eyes", "variant": "careful" })).unwrap();
    for (vision, place) in [
        (json!({ "provider": "p", "model": "main" }), "vision.model"),
        (
            json!({ "provider": "p", "model": "eyes", "variant": "gone" }),
            "vision.variant",
        ),
        (
            json!({ "provider": "", "model": "", "reasoning": "deep" }),
            "vision",
        ),
    ] {
        let error = check(vision).unwrap_err();
        assert!(error.contains(place), "{error}");
    }
}

#[test]
fn a_chat_is_translated_only_by_a_model_that_is_there() {
    let chat = |enabled: bool| {
        let mut input = with("conversation", json!({ "enabled": false }));
        input["translation"] =
            json!({ "enabled": enabled, "provider": "missing", "model": "missing" });
        parse_config(input)
    };
    let message = chat(true).unwrap_err().message;
    assert!(message.contains("translation.model"), "{message}");
    assert!(chat(false).is_ok());
}

#[test]
fn a_connector_has_one_transport_and_a_web_address() {
    let server = |value: Value| parse_config(with("mcp", json!({ "servers": { "one": value } })));
    assert!(server(json!({ "url": "https://x.invalid" })).is_ok());
    assert!(server(json!({ "command": "bun" })).is_ok());
    assert!(server(json!({ "url": "https://x.invalid", "command": "bun" })).is_err());
    assert!(server(json!({ "url": "file:///tmp/socket" })).is_err());
}
