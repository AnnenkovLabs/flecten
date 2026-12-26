use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use fl_observability::{
    FlushOptions, PostHogBatchItem, PostHogClient, PostHogOptions, PostHogTarget,
    is_telemetry_disabled_by_env, resolve_posthog_batch_url,
};

use crate::support::{env, server};

fn client(url: &str, now: Arc<AtomicU64>) -> PostHogClient {
    let batch_url = format!("{url}/batch/");
    PostHogClient::new(PostHogOptions {
        target: Box::new(move || {
            Some(PostHogTarget {
                api_key: "k".into(),
                batch_url: batch_url.clone(),
            })
        }),
        flush_interval: Some(std::time::Duration::ZERO),
        batch_size: Some(100),
        max_queue_size: Some(3),
        now_ms: Some(Box::new(move || now.load(Ordering::Relaxed))),
    })
}

fn item(event: &str) -> PostHogBatchItem {
    PostHogBatchItem {
        event: event.into(),
        distinct_id: "d".into(),
        timestamp: "t".into(),
        uuid: "u".into(),
        properties: Default::default(),
    }
}

#[tokio::test]
async fn backs_off_after_a_server_failure_and_keeps_the_newest() {
    let (url, bodies) = server(500).await;
    let now = Arc::new(AtomicU64::new(0));
    let client = client(&url, now.clone());
    for name in ["a", "b", "c", "d"] {
        client.enqueue(item(name));
    }
    assert_eq!(client.queue_length(), 3);
    let strict = FlushOptions {
        throw_on_error: true,
        ..Default::default()
    };
    let error = client.flush(strict).await.unwrap_err();
    assert_eq!(error.message, "PostHog HTTP 500");
    assert_eq!(bodies.lock().unwrap()[0]["batch"][0]["event"], "b");
    now.store(29_999, Ordering::Relaxed);
    client.flush(FlushOptions::default()).await.unwrap();
    assert_eq!(bodies.lock().unwrap().len(), 1);
    now.store(30_000, Ordering::Relaxed);
    client.flush(FlushOptions::default()).await.unwrap();
    assert_eq!(bodies.lock().unwrap().len(), 2);
    assert_eq!(client.queue_length(), 3);
}

#[tokio::test]
async fn drops_a_batch_that_can_never_be_accepted() {
    let (url, _) = server(401).await;
    let client = client(&url, Arc::default());
    client.enqueue(item("a"));
    client.flush(FlushOptions::default()).await.unwrap();
    assert_eq!(client.queue_length(), 0);
}

#[test]
fn builds_batch_urls_and_honours_opt_outs() {
    let url = |host| resolve_posthog_batch_url(host).map(|(_, batch)| batch);
    assert_eq!(
        url("https://eu.i.posthog.com").unwrap(),
        "https://eu.i.posthog.com/batch/"
    );
    assert_eq!(url("https://h/capture/").unwrap(), "https://h/capture/");
    assert_eq!(url("http://[::1]:9/x").unwrap(), "http://[::1]:9/x/batch/");
    assert!(url("http://example.com").is_err());
    assert!(url("https://a:b@example.com").is_err());
    assert!(is_telemetry_disabled_by_env(&env(&[
        ("DO_NOT_TRACK", "1"),
        ("FLECTEN_TELEMETRY", "1")
    ])));
    assert!(is_telemetry_disabled_by_env(&env(&[("CI", "true")])));
    assert!(!is_telemetry_disabled_by_env(&env(&[
        ("CI", "true"),
        ("FLECTEN_TELEMETRY", "on")
    ])));
}
