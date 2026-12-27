use fl_base::testing::temp_dir;
use fl_config::{
    ModelConfig, ModelCost, cost_of, default_config, input_modalities, migrate_data_directory,
    model_notes, model_notes_text, note_for, parse_address, priced_model,
};
use fl_events::Usage;

#[test]
fn notes_parse_and_match_other_spellings() {
    let notes = model_notes().unwrap();
    let astra = note_for("openai/GPT-6.3-Astra", None).unwrap();
    assert_eq!(astra, notes[0]);
    assert!(note_for("gpt-6.3-astra-high", None).is_some());
    assert!(note_for("gpt-63-astra", None).is_none());
    let mut config = default_config();
    config.providers["openai"]
        .models
        .insert("gpt-6.3-astra".to_owned(), ModelConfig::default());
    let text = model_notes_text(&config);
    assert!(text.starts_with("Model notes:\n\n## GPT Astra 6.3\nAddresses: openai/gpt-6.3-astra"));
    assert!(text.ends_with("Your own work in this chat runs on openai/gpt-5.1."));
}

#[test]
fn every_model_has_one_note_under_every_spelling_of_its_name() {
    let notes = model_notes().unwrap();
    let mut seen = std::collections::HashSet::new();
    for note in notes.iter() {
        for id in &note.models {
            assert!(seen.insert(id.clone()), "{id} is in two notes");
            assert_eq!(note_for(id, None).unwrap().name, note.name, "{id}");
        }
    }
    for id in [
        "anthropic/claude-opus-5-5",
        "claude-opus-5.5",
        "claude-5-5-opus",
        "claude-opus-5-5-high",
    ] {
        assert_eq!(note_for(id, None).unwrap().name, "Claude Opus 5.5", "{id}");
    }
    let relay = ModelConfig {
        canonical_id: Some("openai/gpt-6-sol".to_owned()),
        ..ModelConfig::default()
    };
    assert_eq!(
        note_for("relay-name", Some(&relay)).unwrap().name,
        "GPT Sol"
    );
    assert_eq!(
        note_for("claude-opus-4-1", None).map(|note| note.name),
        None
    );
}

#[test]
fn addresses_modalities_and_cost() {
    let mut config = default_config();
    let address = parse_address(&config, "openrouter/meta/llama");
    assert_eq!(address, Some(("openrouter", "meta/llama")));
    assert_eq!(parse_address(&config, "nobody/x"), None);
    assert_eq!(input_modalities(&config), None);
    let model = ModelConfig {
        vision: Some(true),
        cost: Some(ModelCost {
            input: 2.0,
            output: 10.0,
            cache_read: Some(0.5),
            cache_write: None,
            ..ModelCost::default()
        }),
        ..ModelConfig::default()
    };
    config.providers["openai"]
        .models
        .insert("gpt-5.1".to_owned(), model.clone());
    assert_eq!(input_modalities(&config).unwrap(), ["text", "image"]);
    // A switch of the user wins over what the catalog says.
    let switched = serde_json::json!({ "modalities": { "input": ["text", "image"] }, "vision": false, "audio": true, "pdf": true });
    let mut other = config.clone();
    other.providers["openai"].models.insert(
        "gpt-5.1".to_owned(),
        serde_json::from_value(switched).unwrap(),
    );
    assert_eq!(input_modalities(&other).unwrap(), ["text", "pdf", "audio"]);
    let usage = Usage {
        input: 1_000_000,
        output: 100_000,
        cached: 500_000,
        ..Usage::default()
    };
    assert_eq!(cost_of(&usage, Some(&model), None), Some(1.0 + 0.25 + 1.0));
}

#[test]
fn a_long_request_and_an_hour_long_cache_write_have_their_own_prices() {
    let mut config = default_config();
    let model: ModelConfig = serde_json::from_value(serde_json::json!({
        "protocol": "anthropic-messages",
        "compat": { "promptCacheTtl": "1h" },
        "cost": { "input": 3, "output": 15, "cacheWrite": 3.75,
            "tiers": [{ "above": 200000, "input": 6, "output": 22 }] },
    }))
    .unwrap();
    config.providers["openai"]
        .models
        .insert("claude".to_owned(), model);
    let priced = priced_model(&config, "openai", "claude");
    let usage = |input, cache_write| Usage {
        input,
        cache_write: Some(cache_write),
        ..Usage::default()
    };
    let cost = |usage| cost_of(&usage, priced.as_ref(), None).unwrap_or_default();
    assert!((cost(usage(100_000, 100_000)) - 0.6).abs() < 1e-9);
    assert!((cost(usage(1_000_000, 0)) - 6.0).abs() < 1e-9);
}

#[cfg(unix)]
#[test]
fn legacy_data_moves_and_keeps_its_old_name() {
    let directory = temp_dir();
    std::fs::create_dir(directory.join(".liquid")).unwrap();
    std::fs::write(directory.join(".liquid/x"), "1").unwrap();
    migrate_data_directory(&directory).unwrap();
    assert!(directory.join(".liquid").is_symlink());
    assert_eq!(
        std::fs::read_to_string(directory.join(".flecten/x")).unwrap(),
        "1"
    );
    std::fs::remove_file(directory.join(".liquid")).unwrap();
    std::fs::create_dir(directory.join(".liquid")).unwrap();
    let message = migrate_data_directory(&directory).unwrap_err().message;
    assert!(message.contains("contain data"), "{message}");

    // A project that never had the old name gets it too, so an older app writes to the same place.
    for exists in [false, true] {
        let directory = temp_dir();
        if exists {
            std::fs::create_dir(directory.join(".flecten")).unwrap();
        }
        for _ in 0..2 {
            migrate_data_directory(&directory).unwrap();
        }
        std::fs::write(directory.join(".liquid/late"), "2").unwrap();
        assert!(directory.join(".flecten/late").is_file());
    }
}
