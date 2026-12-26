//! What Settings do with a provider: its models, its key and its limits.

use serde_json::{Value, json};

use crate::http::{json as answer, says_ok, serve};
use crate::provider::serve as silent;
use crate::support::Home;

fn saved(home: &Home) -> Value {
    serde_json::from_str(&std::fs::read_to_string(home.dir.join("config.json")).unwrap()).unwrap()
}

#[tokio::test]
async fn a_refreshed_provider_loses_what_it_no_longer_has_everywhere() {
    let service = serve(|request| {
        if request.line != "GET /v1/models" {
            return Some((
                400,
                "application/json",
                r#"{"error":{"message":"off"}}"#.into(),
            ));
        }
        let model = |id: &str| json!({ "id": id, "object": "model", "context_length": 64_000 });
        answer(&json!({ "object": "list", "data": [model("kept"), model("new")] }))
    })
    .await;
    let home = Home::with(&service.provider(), |config| {
        config["model"] = "gone".into();
        config["conversation"] =
            json!({ "enabled": false, "talker": { "provider": "test", "model": "stale" } });
        config["smallTasks"] = json!({ "provider": "test", "model": "gone" });
        config["providers"]["test"]["apiKey"] = "sk-local-test".into();
        config["providers"]["test"]["models"] = json!({
            "kept": { "name": "My renamed model", "context": 8000 },
            "gone": { "name": "Gone" },
            "stale": { "name": "Stale" },
        });
    });
    let mut sidecar = home.start_with(&service.instead_of_the_net());
    let done = sidecar
        .get(json!({ "type": "provider.actualize", "id": "test" }))
        .await;
    let result = &done["result"];
    assert_eq!(
        json!([
            result["added"],
            result["removed"],
            result["updated"],
            result["probedModel"]
        ]),
        json!([["new"], ["gone", "stale"], ["kept"], "kept"])
    );
    let warned = |warning: &Value| {
        ["gone", "kept"]
            .iter()
            .all(|id| warning.as_str().unwrap().contains(id))
    };
    assert!(
        result["warnings"].as_array().unwrap().iter().any(warned),
        "{result}"
    );
    assert_eq!(done["info"]["model"], "kept");
    assert_eq!(
        sidecar.of("status").await["model"],
        "kept",
        "the model menu follows at once"
    );

    let now = saved(&home);
    let models = now["providers"]["test"]["models"].as_object().unwrap();
    assert_eq!(models.keys().collect::<Vec<_>>(), ["kept", "new"]);
    assert_eq!(
        (&models["kept"]["name"], &models["kept"]["context"]),
        (&json!("My renamed model"), &json!(64_000))
    );
    assert_eq!(
        (&now["model"], now["conversation"].get("talker")),
        (&json!("kept"), None)
    );
    assert!(
        ["", "null"].contains(&now["smallTasks"]["model"].as_str().unwrap_or("null")),
        "{now}"
    );
    sidecar.end().await;
}

#[tokio::test]
async fn a_new_sign_in_counts_at_once_and_stays_hidden() {
    let service = serve(|_| says_ok()).await;
    let home = Home::with(&service.provider(), |_| {});
    let token = home.dir.join("token");
    std::fs::write(&token, "first-credential").unwrap();
    let mut config = saved(&home);
    config["providers"]["test"]["auth"] =
        json!({ "command": "cat", "args": [token], "refreshIntervalMs": 3_600_000 });
    std::fs::write(home.dir.join("config.json"), config.to_string()).unwrap();
    let mut sidecar = home.start();
    sidecar.run("s_a", "Hi").await;
    std::fs::write(&token, "second-credential").unwrap();
    sidecar.run("s_a", "Hi").await;
    let sent = || {
        service
            .seen()
            .last()
            .unwrap()
            .header("authorization")
            .to_owned()
    };
    assert_eq!(sent(), "Bearer first-credential");
    let again =
        |model: &str| json!({ "type": "provider.reauthorize", "id": "test", "model": model });
    let checked = sidecar.get(again("m")).await;
    assert_eq!(checked["result"]["ok"], true, "{checked}");
    sidecar.run("s_a", "Hi").await;
    assert_eq!(sent(), "Bearer second-credential");
    let shown = sidecar.get(json!({ "type": "settings.get" })).await;
    assert!(!shown.to_string().contains("second-credential"));
    assert_eq!(
        sidecar.ask(again("unknown")).await["error"],
        "Unknown provider or model"
    );
    sidecar.end().await;
}

#[tokio::test]
async fn an_older_draft_of_the_settings_changes_only_the_models_that_were_edited() {
    let models = json!({
        "m": { "name": "Active", "context": 8000, "output": 1000, "tools": true },
        "gone": { "name": "Gone" },
        "deleted": { "name": "Deleted" },
    });
    let home = Home::with(&silent(Vec::new()).await, |config| {
        config["providers"]["test"]["models"] = models.clone();
        config["providers"]["test"]["modelMetadataBaseline"] = models.clone();
        config["providers"]["test"]["modelAutoRefresh"] = json!({ "enabled": true });
    });
    let service = serve(|_| Some((404, "text/plain", String::new()))).await;
    let mut sidecar = home.start_with(&service.instead_of_the_net());
    let baseline =
        sidecar.get(json!({ "type": "settings.get" })).await["settings"]["config"].clone();
    // Meanwhile the provider was asked again and its models changed.
    let mut fresh = baseline.clone();
    let found = json!({
        "m": { "name": "Active", "context": 64_000, "output": 1000, "tools": true },
        "deleted": { "name": "Deleted" },
        "added": { "context": 32_000 },
    });
    fresh["providers"]["test"]["models"] = found.clone();
    fresh["providers"]["test"]["modelMetadataBaseline"] = found.clone();
    sidecar
        .get(json!({ "type": "settings.save", "config": fresh }))
        .await;

    let mut draft = baseline.clone();
    let edited = &mut draft["providers"]["test"];
    edited["models"]["m"]["name"] = "My active model".into();
    edited["models"].as_object_mut().unwrap().remove("deleted");
    edited["models"]["local"] = json!({ "name": "Local model" });
    edited["modelAutoRefresh"] = json!({ "enabled": true, "overwriteManual": true });
    sidecar
        .get(json!({ "type": "settings.save", "config": draft, "baseline": baseline }))
        .await;
    let now = sidecar.get(json!({ "type": "settings.get" })).await;
    let now = &now["settings"]["config"]["providers"]["test"];
    let wanted = json!({
        "m": { "name": "My active model", "context": 64_000, "output": 1000, "tools": true },
        "added": { "context": 32_000 },
        "local": { "name": "Local model" },
    });
    assert_eq!(
        (&now["models"], &now["modelMetadataBaseline"]),
        (&wanted, &found)
    );
    assert_eq!(now["modelAutoRefresh"]["overwriteManual"], true);
    let null = json!({ "type": "settings.save", "config": draft, "baseline": null });
    assert_eq!(sidecar.ask(null).await["ok"], false);
    sidecar.end().await;
}

#[tokio::test]
async fn the_limits_of_a_model_are_looked_up_with_the_saved_key_and_change_nothing() {
    const ID: &str = "vendor/model-4.1-flash";
    let service = serve(|request| {
        if request.line != "GET /v1/models" {
            return Some((404, "text/plain", "not found".into()));
        }
        answer(&json!({ "data": [{
            "id": ID, "context_length": 1_048_576, "max_output_tokens": 65_536,
            "supports_tools": true, "supports_reasoning": true,
            "reasoning_options": [{ "type": "effort", "values": ["low", "high", "max"] }],
        }] }))
    })
    .await;
    let home = Home::with(&service.provider(), |config| {
        config["providers"]["test"]["apiKey"] = "metadata-secret".into();
    });
    let mut sidecar = home.start_with(&service.instead_of_the_net());
    let shown = sidecar.get(json!({ "type": "settings.get" })).await["settings"]["config"].clone();
    let before = saved(&home);
    let provider = &shown["providers"]["test"];
    let draft = json!({ "type": "provider.draft", "provider": provider, "providerId": "test" });
    let token = sidecar.get(draft).await["result"]["draftToken"].clone();
    let lookup =
        |token: &Value| json!({ "type": "model.metadata", "draftToken": token, "model": ID });
    let found = sidecar.get(lookup(&token)).await;
    let model = &found["result"]["model"];
    for (field, value) in [
        ("context", json!(1_048_576)),
        ("output", json!(65_536)),
        ("tools", json!(true)),
        ("reasoning", json!(true)),
        ("reasoningLevels", json!(["low", "high", "max"])),
    ] {
        assert_eq!(model[field], value, "{field}: {found}");
    }
    assert!(!found.to_string().contains("metadata-secret"));
    let asked: Vec<_> = service
        .seen()
        .into_iter()
        .filter(|r| !r.line.starts_with("CONNECT"))
        .collect();
    assert_eq!(asked[0].header("authorization"), "Bearer metadata-secret");
    assert!(asked.iter().all(|request| request.line.starts_with("GET ")));
    assert_eq!(saved(&home), before);
    let error = sidecar.ask(lookup(&json!("missing"))).await["error"].to_string();
    assert!(error.contains("invalid or expired"), "{error}");
    sidecar.end().await;
}
