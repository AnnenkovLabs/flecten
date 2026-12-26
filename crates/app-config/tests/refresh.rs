use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use axum::routing::get;
use fl_app_config::ProviderAutoRefresh;
use fl_ports::ConfigHost;
use serde_json::json;
use tokio::sync::Notify;

use crate::support::{Host, config};

async fn serve(body: String, entered: Arc<Notify>, release: Arc<Notify>) -> String {
    let models = move || {
        let (body, entered, release) = (body.clone(), entered.clone(), release.clone());
        async move {
            entered.notify_one();
            release.notified().await;
            release.notify_one();
            ([("content-type", "application/json")], body)
        }
    };
    let app = Router::new().route("/v1/models", get(models));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{address}/v1")
}

#[tokio::test]
async fn a_refresh_updates_models_and_keeps_what_the_person_changed_meanwhile() {
    let body = json!({ "data": [
        { "id": "active", "context_length": 64000, "max_output_tokens": 4000 },
        { "id": "added", "context_length": 32000 }
    ] });
    let (entered, release) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let address = serve(body.to_string(), entered.clone(), release.clone()).await;
    let old = json!({ "name": "Active", "context": 8000, "output": 1000 });
    let host = Host::new(config(json!({
        "useDefaults": false, "provider": "relay", "model": "gone",
        "catalog": { "autoRefresh": false },
        "providers": { "relay": {
            "protocol": "openai-chat", "baseUrl": address, "apiKey": "refresh-secret",
            "modelAutoRefresh": { "enabled": true },
            "models": { "active": old, "gone": { "name": "Gone" } },
            "modelMetadataBaseline": { "active": old, "gone": { "name": "Gone" } }
        } }
    })));
    let notified = Arc::new(Mutex::new(0));
    let failures = Arc::new(Mutex::new(Vec::new()));
    let folder = fl_base::testing::temp_dir();
    let (count, sink) = (notified.clone(), failures.clone());
    let refresh = ProviderAutoRefresh::new(
        &folder,
        host.clone(),
        Arc::new(move || *count.lock().unwrap_or_else(PoisonError::into_inner) += 1),
        Arc::new(move |event| {
            sink.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(event)
        }),
    );
    let run = tokio::spawn(refresh.refresh());
    entered.notified().await;
    host.edit(|c| c.providers["relay"].models["active"].output = Some(2500));
    release.notify_one();
    run.await.expect("run");

    let saved = host.config();
    let relay = &saved.providers["relay"];
    assert_eq!(relay.models["active"].context, Some(64000));
    assert_eq!(relay.models["active"].output, Some(2500));
    assert!(relay.models.contains_key("added") && !relay.models.contains_key("gone"));
    assert_ne!(saved.model, "gone");
    let baseline = relay.model_metadata_baseline.as_ref().expect("baseline");
    assert_eq!(
        baseline["active"].output,
        Some(1000),
        "the edit stays manual"
    );
    assert_eq!(
        (
            host.commits(),
            *notified.lock().unwrap_or_else(PoisonError::into_inner)
        ),
        (1, 1)
    );
    assert!(
        failures
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    );

    host.edit(|c| c.providers["relay"].base_url = "http://127.0.0.1:1/v1".into());
    refresh.refresh().await;
    let failed = failures
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert_eq!(failed.len(), 1);
    assert!(!format!("{failed:?}").contains("refresh-secret"));
    assert_eq!(host.commits(), 1);
    refresh.dispose().await;
}

/// A provider with one saved model that is asked again on its own.
fn relay(address: &str) -> Arc<Host> {
    let model = json!({ "active": { "context": 8000 } });
    Host::new(config(json!({
        "useDefaults": false, "provider": "relay", "model": "active",
        "catalog": { "autoRefresh": false },
        "providers": { "relay": {
            "protocol": "openai-chat", "baseUrl": address, "apiKey": "refresh-secret",
            "modelAutoRefresh": { "enabled": true },
            "models": model, "modelMetadataBaseline": model,
        } }
    })))
}

fn refresher(host: &Arc<Host>, folder: &std::path::Path) -> ProviderAutoRefresh {
    ProviderAutoRefresh::new(folder, host.clone(), Arc::new(|| {}), Arc::new(|_| {}))
}

#[tokio::test]
async fn models_that_arrive_late_never_bring_a_provider_back() {
    let folder = fl_base::testing::temp_dir();
    let body = json!({ "data": [{ "id": "added", "context_length": 32000 }] }).to_string();
    for change in ["removed", "disabled", "moved"] {
        let (entered, release) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
        let host = relay(&serve(body.clone(), entered.clone(), release.clone()).await);
        let refresh = refresher(&host, &folder);
        let run = tokio::spawn(refresh.refresh());
        entered.notified().await;
        host.edit(|config| match change {
            "removed" => drop(config.providers.shift_remove("relay")),
            "disabled" => config.providers["relay"].model_auto_refresh = None,
            _ => config.providers["relay"].base_url = "http://127.0.0.1:1/v1".into(),
        });
        let edited = host.config();
        release.notify_one();
        run.await.expect("run");
        assert_eq!((host.commits(), host.config()), (0, edited), "{change}");
        refresh.dispose().await;
    }
}

#[tokio::test]
async fn refreshes_share_one_run_and_an_empty_list_changes_nothing() {
    let folder = fl_base::testing::temp_dir();
    let (entered, release) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let empty = json!({ "data": [] }).to_string();
    let host = relay(&serve(empty, entered.clone(), release.clone()).await);
    let before = host.config();
    let refresh = refresher(&host, &folder);
    let first = tokio::spawn(refresh.refresh());
    entered.notified().await;
    let second = tokio::spawn(refresh.refresh());
    tokio::task::yield_now().await;
    release.notify_one();
    first.await.expect("run");
    second.await.expect("run");
    let again =
        tokio::time::timeout(std::time::Duration::from_millis(50), entered.notified()).await;
    assert!(again.is_err(), "both wait for the same request");
    assert_eq!((host.commits(), host.config()), (0, before));
    refresh.dispose().await;
    refresh.refresh().await;
    let again =
        tokio::time::timeout(std::time::Duration::from_millis(50), entered.notified()).await;
    assert!(again.is_err(), "nothing is asked after the end");
}

#[tokio::test]
async fn a_server_that_never_answers_does_not_hold_up_the_end() {
    let folder = fl_base::testing::temp_dir();
    let (entered, release) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let host = relay(&serve(String::new(), entered.clone(), release).await);
    let refresh = refresher(&host, &folder);
    let run = tokio::spawn(refresh.refresh());
    entered.notified().await;
    let end = tokio::time::timeout(std::time::Duration::from_secs(5), refresh.dispose());
    end.await.expect("the end waits for no server");
    run.await.expect("run");
    assert_eq!(host.commits(), 0);
}
