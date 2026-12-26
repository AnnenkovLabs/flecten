use std::sync::{Arc, Mutex};

use fl_proto::provider_protection::{GatewayConfidence, GatewayKind, ProviderGatewayInspection};
use fl_provider_catalog::{GatewayDetectionOptions, inspect_provider_gateway};
use serde_json::{Value, json};

use crate::support::{ok, serve, status};

#[tokio::test]
async fn recognizes_a_gateway_without_following_redirects() {
    let base = serve(Arc::new(|line, _| match line {
        "GET /" => (
            200,
            "x-new-api-version: 1.0\r\n".to_owned(),
            format!("{}<title> New API </title>", "<div>".repeat(2_000)),
        ),
        "GET /favicon.ico" => (302, "location: /x\r\n".to_owned(), String::new()),
        "GET /logo.png" => (200, String::new(), "x".repeat(200_000)),
        _ => status(404),
    }))
    .await;
    let found = inspect_provider_gateway(&format!("{base}/v1"), Default::default()).await;
    assert_eq!(found.gateway, GatewayKind::NewApi);
    assert_eq!(found.confidence, GatewayConfidence::Confirmed);
    let ids: Vec<&str> = found.evidence.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "probe.http-error",
            "new-api.version-header",
            "new-api.title",
            "probe.redirect",
            "probe.unavailable",
        ]
    );
}

fn json_of(found: &ProviderGatewayInspection) -> Value {
    serde_json::to_value(found).expect("json")
}

fn verdict(found: &ProviderGatewayInspection) -> (GatewayKind, GatewayConfidence) {
    (found.gateway, found.confidence)
}

fn has(found: &ProviderGatewayInspection, id: &str) -> bool {
    found.evidence.iter().any(|entry| entry.id == id)
}

/// `/api/status` of a relay, with more headers.
async fn status_of(data: Value, header: &str) -> ProviderGatewayInspection {
    let body = json!({"success": true, "message": "", "data": data}).to_string();
    let header = header.to_owned();
    let base = serve(Arc::new(move |line, _| match line {
        "GET /api/status" => (200, header.clone(), body.clone()),
        _ => status(404),
    }))
    .await;
    inspect_provider_gateway(&format!("{base}/v1/"), Default::default()).await
}

fn with(mut base: Value, more: &Value) -> Value {
    let more = more.as_object().expect("object").clone();
    base.as_object_mut().expect("object").extend(more);
    base
}

/// A fork may show any name, so only the whole typed answer and a header together name the software.
#[tokio::test]
async fn a_relay_is_named_by_the_shape_of_its_status() {
    use GatewayConfidence::{Confirmed, Suspected, Unknown as NotKnown};
    let common = json!({
        "version": "fixture", "start_time": 1, "email_verification": false, "github_oauth": false,
        "github_client_id": "", "system_name": "A custom relay name", "logo": "", "footer_html": "",
        "wechat_qrcode": "", "wechat_login": false, "server_address": "https://relay.example",
        "turnstile_check": false, "turnstile_site_key": "", "quota_per_unit": 500_000,
        "display_in_currency": true,
    });
    let new = json!({
        "enable_batch_update": false, "enable_drawing": true, "enable_task": true,
        "enable_data_export": true, "data_export_default_time": "hour",
        "default_collapse_sidebar": false, "mj_notify_enabled": false,
    });
    let one = json!({
        "lark_client_id": "", "top_up_link": "", "chat_link": "", "oidc": false,
        "oidc_client_id": "", "oidc_well_known": "", "oidc_authorization_endpoint": "",
        "oidc_token_endpoint": "", "oidc_userinfo_endpoint": "",
    });
    let id = "x-oneapi-request-id: fixture\r\n";
    let new_status = with(common.clone(), &new);
    let one_status = with(common.clone(), &one);
    let odd = with(new_status.clone(), &json!({"quota_per_unit": "500000"}));
    let both = with(new_status.clone(), &one);
    for (name, data, header, expected) in [
        ("new", new_status, id, (GatewayKind::NewApi, Confirmed)),
        (
            "one",
            one_status.clone(),
            id,
            (GatewayKind::OneApi, Confirmed),
        ),
        (
            "one alone",
            one_status,
            "",
            (GatewayKind::OneApi, Suspected),
        ),
        ("a wrong type", odd, "", (GatewayKind::Unknown, NotKnown)),
        (
            "the common part",
            common,
            "",
            (GatewayKind::Unknown, Suspected),
        ),
        ("both", both, id, (GatewayKind::Unknown, Suspected)),
        (
            "only the header",
            json!(null),
            id,
            (GatewayKind::Unknown, Suspected),
        ),
    ] {
        let found = status_of(data, header).await;
        assert_eq!(verdict(&found), expected, "{name}: {}", json_of(&found));
    }
}

#[tokio::test]
async fn branding_and_a_version_are_told_without_their_values() {
    let page = r#"<title>New API</title><a href="https://github.com/QuantumNous/new-api">Source</a><script src="https://tracker.example/collect"></script><link rel="icon" href="https://tracker.example/icon">"#;
    let asked = Arc::new(Mutex::new(0));
    let count = asked.clone();
    let base = serve(Arc::new(move |_, _| {
        *count.lock().expect("count") += 1;
        ok(page)
    }))
    .await;
    let found = inspect_provider_gateway(&format!("{base}/v1"), Default::default()).await;
    assert_eq!(
        verdict(&found),
        (GatewayKind::Unknown, GatewayConfidence::Unknown)
    );
    assert!(has(&found, "new-api.title") && has(&found, "new-api.repository-link"));
    // Nothing that the page names is fetched.
    assert_eq!(*asked.lock().expect("count"), 4);

    let base = serve(Arc::new(|_, _| {
        let header = "x-new-api-version: v0.11.0-secret\r\n".to_owned();
        (404, header, "X".repeat(128 * 1024 + 1))
    }))
    .await;
    let found = inspect_provider_gateway(&format!("{base}/v1"), Default::default()).await;
    assert_eq!(
        verdict(&found),
        (GatewayKind::NewApi, GatewayConfidence::Confirmed)
    );
    assert!(!json_of(&found).to_string().contains("v0.11.0"));
}

#[tokio::test]
async fn probes_carry_no_key_and_go_to_the_prefix_and_the_root() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let base = serve(Arc::new(move |line, request| {
        log.lock().expect("log").push(request.to_lowercase());
        assert!(line.starts_with("GET "));
        (
            302,
            "location: http://127.0.0.1:1/steal\r\n".to_owned(),
            String::new(),
        )
    }))
    .await;
    let address = format!("{base}/proxy/v1?api_key=secret#private");
    let found = inspect_provider_gateway(&address, Default::default()).await;
    assert_eq!(
        verdict(&found),
        (GatewayKind::Unknown, GatewayConfidence::Unknown)
    );
    assert!(
        found
            .evidence
            .iter()
            .all(|entry| entry.id == "probe.redirect")
    );
    let seen = seen.lock().expect("log");
    assert_eq!(seen.len(), 6);
    for path in ["get /proxy/api/status ", "get /api/status "] {
        assert!(seen.iter().any(|request| request.starts_with(path)));
    }
    for word in ["secret", "private", "authorization", "cookie", "referer"] {
        assert!(!seen.iter().any(|request| request.contains(word)), "{word}");
    }
}

#[tokio::test]
async fn addresses_that_are_not_public_web_pages_are_not_asked() {
    for address in [
        "https://user:password@relay.example/v1",
        "file:///tmp/.env",
        "not a URL",
    ] {
        let found = inspect_provider_gateway(address, Default::default()).await;
        assert_eq!(found.evidence[0].id, "probe.invalid-url");
        assert!(!json_of(&found).to_string().contains("password"));
    }
}

#[tokio::test]
async fn a_stop_does_not_wait_for_a_silent_relay() {
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", silent.local_addr().expect("address"));
    let options = GatewayDetectionOptions::default();
    let signal = options.signal.clone();
    let (found, ()) = tokio::join!(inspect_provider_gateway(&base, options), async {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        signal.cancel();
    });
    assert_eq!(
        verdict(&found),
        (GatewayKind::Unknown, GatewayConfidence::Unknown)
    );
    assert!(
        found
            .evidence
            .iter()
            .all(|entry| entry.id == "probe.cancelled")
    );
}
