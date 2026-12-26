use fl_config::ModelConfig;
use fl_provider_catalog::{ActualizeOptions, actualize_models};
use indexmap::IndexMap;
use serde_json::{Value, json};

fn models(value: Value) -> IndexMap<String, ModelConfig> {
    serde_json::from_value(value).expect("models")
}

#[test]
fn a_refresh_keeps_manual_fields_and_valid_limits() {
    let baseline = models(json!({
        "a": {"name": "A", "context": 100, "tools": true},
        "removed": {},
    }));
    let existing = models(json!({
        "a": {"name": "Mine", "context": 100, "output": 90, "tools": true},
    }));
    let discovered = models(json!({
        "a": {"name": "A2", "context": 50, "tools": false},
        "removed": {},
        "new": {},
    }));
    let options = ActualizeOptions {
        baseline: Some(&baseline),
        overwrite_manual: false,
    };
    let result = actualize_models(&existing, &discovered, Some(options));
    let a = &result.models["a"];
    assert_eq!(
        (a.name.as_deref(), a.context, a.tools),
        (Some("Mine"), Some(100), Some(false))
    );
    assert_eq!(result.updated[0].fields, ["tools"]);
    assert_eq!(result.added, ["new"]);

    let manual = actualize_models(&existing, &discovered, None);
    assert_eq!(manual.models["a"].context, Some(50));
    assert_eq!(manual.models["a"].name.as_deref(), Some("Mine"));
}

/// The models after a refresh, as they are written to the settings, and what the notice says.
fn refresh(
    existing: Value,
    discovered: Value,
    baseline: Option<Value>,
    overwrite: bool,
) -> (Value, Value) {
    let baseline = baseline.map(models);
    let options = ActualizeOptions {
        baseline: baseline.as_ref(),
        overwrite_manual: overwrite,
    };
    let result = actualize_models(&models(existing), &models(discovered), Some(options));
    let updated: Vec<_> = result
        .updated
        .iter()
        .map(|entry| (&entry.id, &entry.fields))
        .collect();
    let notice = json!({"added": result.added, "removed": result.removed, "updated": updated});
    (json!(result.models), notice)
}

#[test]
fn supplied_facts_change_and_what_the_person_set_or_cleared_stays() {
    let known = json!({"name": "Model", "context": 32_000, "output": 4_000, "tools": true, "vision": true, "source": "api"});
    let mine = json!({"name": "My model", "context": 16_000, "output": 4_000, "tools": false, "source": "api",
        "headers": {"x-tenant": "private"}, "disabled": true});
    let fresh = json!({"name": "Renamed model", "context": 64_000, "output": 8_000, "tools": true, "vision": true,
        "reasoning": true, "structuredOutput": true, "audio": true, "pdf": true, "computerUse": true,
        "promptCache": true, "parallelToolCalls": true, "interleavedReasoning": true, "source": "api"});
    let (after, notice) = refresh(
        json!({"model": mine}),
        json!({"model": fresh}),
        Some(json!({"model": known})),
        false,
    );
    let mut expected = fresh.clone();
    for key in ["name", "context", "tools", "headers", "disabled"] {
        expected[key] = mine[key].clone();
    }
    expected
        .as_object_mut()
        .expect("object")
        .shift_remove("vision");
    assert_eq!(after["model"], expected);
    let fields = notice["updated"][0][1].as_array().expect("fields");
    assert!(
        fields.contains(&json!("output")) && !fields.contains(&json!("context")),
        "{notice}"
    );
}

#[test]
fn deleted_models_stay_deleted_and_missing_ones_leave() {
    let known = json!({"automatic": {"name": "Automatic"}, "edited": {"name": "Edited", "tools": true},
        "deleted": {"name": "Deleted"}});
    let mine = json!({"automatic": {"name": "Automatic", "verified": {"text": true, "at": "2026-11-15"}},
        "edited": {"name": "Edited", "tools": false}, "manual": {"name": "Manual", "context": 1234}});
    let fresh = json!({"deleted": {"name": "Deleted"}, "added": {"name": "New", "tools": true}});
    let (after, notice) = refresh(mine, fresh, Some(known), false);
    assert_eq!(after, json!({"added": {"name": "New", "tools": true}}));
    assert_eq!(
        notice,
        json!({"added": ["added"], "removed": ["automatic", "edited", "manual"], "updated": []})
    );
}

#[test]
fn a_first_refresh_protects_existing_facts_and_the_next_follows_new_ones() {
    let mine = json!({"model": {"name": "Custom", "context": 16_000, "tools": false}});
    let first =
        json!({"model": {"name": "Model", "context": 64_000, "output": 4_000, "tools": true}});
    let (after, _) = refresh(mine, first.clone(), None, false);
    let expected = |output: u64| json!({"model": {"name": "Custom", "context": 16_000, "output": output, "tools": false}});
    assert_eq!(after, expected(4_000));
    let second =
        json!({"model": {"name": "Model", "context": 128_000, "output": 8_000, "tools": true}});
    assert_eq!(
        refresh(after, second, Some(first), false).0,
        expected(8_000)
    );
}

#[test]
fn overwriting_restores_facts_and_keeps_how_a_model_is_called() {
    let options = json!({"apiId": "upstream-model", "disabled": true, "headers": {"tenant": "private"},
        "extraBody": {"temperature": 0}, "variants": {"fast": {"name": "Fast", "temperature": 0.2}}});
    let mut mine = options.clone();
    mine["name"] = json!("Custom");
    mine["tools"] = json!(false);
    let fresh = json!({"model": {"name": "Model", "tools": true, "pdf": true}, "deleted": {"name": "Restored"}});
    let known = json!({"deleted": {"name": "Deleted"}});
    let (after, notice) = refresh(
        json!({"model": mine, "manual": {"name": "Manual"}}),
        fresh,
        Some(known),
        true,
    );
    let mut expected = options;
    for (key, value) in [
        ("name", json!("Model")),
        ("tools", json!(true)),
        ("pdf", json!(true)),
    ] {
        expected[key] = value;
    }
    assert_eq!(
        after,
        json!({"model": expected, "deleted": {"name": "Restored"}})
    );
    assert_eq!(notice["removed"], json!(["manual"]));
}

#[test]
fn fresh_limits_never_break_the_limits_that_the_person_set() {
    let known = json!({"reduced": {"context": 128_000, "input": 64_000, "output": 4_000},
        "enlarged": {"context": 128_000, "input": 8_000, "output": 4_000}, "new": {"context": 128_000}});
    let mine = json!({"reduced": {"context": 8_000, "input": 4_000, "output": 4_000},
        "enlarged": {"context": 128_000, "input": 64_000, "output": 4_000}, "new": {"context": 8_000}});
    let fresh = json!({"reduced": {"context": 128_000, "input": 128_000, "output": 65_000, "pdf": true},
        "enlarged": {"context": 32_000, "input": 16_000, "output": 8_000, "audio": true},
        "new": {"context": 128_000, "input": 128_000, "output": 65_000, "tools": true}});
    let (after, notice) = refresh(mine.clone(), fresh, Some(known), false);
    let mut expected = mine;
    expected["reduced"]["pdf"] = json!(true);
    expected["enlarged"]["audio"] = json!(true);
    expected["new"]["tools"] = json!(true);
    assert_eq!(after, expected);
    assert_eq!(
        notice["updated"],
        json!([
            ["reduced", ["pdf"]],
            ["enlarged", ["audio"]],
            ["new", ["tools"]]
        ])
    );
}
