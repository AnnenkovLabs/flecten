//! The two stores, their pairs, the Firefox restart and the limits of a download.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::StatusCode;
use axum::routing::get;
use fl_base::{Abort, codes, hash};
use fl_browser_extensions::{Choice, Extensions, Fetch, HttpFetch, Source, parse_source};
use fl_proto_services::browser_extensions::BrowserMode;

use crate::fixtures::*;

const GECKO: &str = "pair@b.invalid";

/// Both stores, one pair in Mozilla's list; a wrong `hash` makes the Firefox build fail.
fn stores(root: &std::path::Path, signer: &Signer, wrong: Option<&'static str>) -> Extensions {
    let chrome = signer.crx(&zip(&[(
        "manifest.json",
        &manifest(r#""permissions":["tabs"]"#),
    )]));
    let gecko = format!(r#""browser_specific_settings":{{"gecko":{{"id":"{GECKO}"}}}}"#);
    let xpi = zip(&[("manifest.json", &manifest(&gecko))]);
    let sum = wrong.map_or_else(|| hash::sha256_hex(&xpi), str::to_owned);
    let id = signer.id.clone();
    open(root, move |url| {
        if url.contains("browser-mappings") {
            format!(
                r#"{{"next":null,"results":[{{"extension_id":"{id}","addon_guid":"{GECKO}"}}]}}"#
            )
            .into_bytes()
        } else if url.contains("/api/") {
            format!(r#"{{"guid":"{GECKO}","current_version":{{"file":{{"url":"https://store.invalid/a.xpi","hash":"sha256:{sum}"}}}}}}"#).into_bytes()
        } else if url.contains("google.com") {
            chrome.clone()
        } else {
            xpi.clone()
        }
    })
}

#[tokio::test]
async fn a_pair_is_one_item_and_a_running_firefox_waits_for_a_restart() {
    let (temp, signer) = (Temp::new(), Signer::new());
    let extensions = stores(&temp.0, &signer, None);
    let restarts = Arc::new(AtomicUsize::new(0));
    let count = restarts.clone();
    let listener: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
    });
    extensions.on_restart_needed(&listener);
    assert!(extensions.firefox_paths().unwrap().is_empty());
    let signal = Abort::new();
    let first = extensions
        .install(&signer.id, &signal, Choice::default())
        .await
        .unwrap();
    let modes: Vec<_> = first
        .extension
        .builds
        .iter()
        .map(|b| (b.mode, b.pending))
        .collect();
    assert_eq!(
        modes,
        [(BrowserMode::Devtools, false), (BrowserMode::Browse, true)]
    );
    assert_eq!(restarts.load(Ordering::Relaxed), 1);
    assert_eq!(extensions.firefox_paths().unwrap().len(), 1);
    assert!(!extensions.list().unwrap()[0].builds[1].pending);
    let from = "https://addons.mozilla.org/en-US/firefox/addon/x/";
    let again = extensions
        .install(from, &signal, Choice::default())
        .await
        .unwrap();
    assert_eq!(again.extension.id, signer.id);
    assert_eq!(extensions.list().unwrap().len(), 1);
    extensions.remove(&signer.id).await.unwrap();
    assert!(extensions.firefox_paths().unwrap().is_empty());
    extensions.firefox_closed();
}

#[tokio::test]
async fn a_build_that_fails_leaves_the_other_and_says_why() {
    let (temp, signer) = (Temp::new(), Signer::new());
    let installed = stores(&temp.0, &signer, Some("00"))
        .install(&signer.id, &Abort::new(), Choice::default())
        .await
        .unwrap();
    assert_eq!(installed.extension.builds.len(), 1);
    assert_eq!(installed.failed[0].mode, BrowserMode::Browse);
    assert!(
        installed.failed[0]
            .reason
            .contains("does not match the store's checksum")
    );
}

#[test]
fn an_address_names_its_store() {
    let chrome = "a".repeat(32);
    assert_eq!(
        parse_source(&format!(
            "https://chromewebstore.google.com/detail/n/{chrome}"
        ))
        .unwrap(),
        Source::ChromeWebStore { id: chrome.clone() }
    );
    assert_eq!(
        parse_source("https://addons.mozilla.org/en-US/firefox/addon/%7Ba%7D/").unwrap(),
        Source::FirefoxAddOns { slug: "{a}".into() }
    );
    assert!(parse_source(&format!("https://evil.invalid/detail/{chrome}")).is_err());
}

#[tokio::test]
async fn a_download_is_limited_to_100_mb_and_a_status_is_told() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let endless = || async {
        let chunk: &[u8] = &[0; 1024 * 1024];
        let chunks = (0..101).map(move |_| Ok::<_, std::io::Error>(chunk.to_vec()));
        Body::from_stream(futures_util::stream::iter(chunks))
    };
    let app = Router::new()
        .route("/big", get(endless))
        .route("/no", get(|| async { StatusCode::NOT_FOUND }))
        .route("/ok", get(|| async { "body" }));
    tokio::spawn(async move { axum::serve(listener, app).await });
    let fetch = |path: &str| HttpFetch.get(format!("{base}{path}"), Abort::new());
    assert_eq!(fetch("/ok").await.unwrap(), b"body");
    assert_eq!(
        fetch("/no").await.unwrap_err().message,
        "The store answered HTTP 404."
    );
    let error = fetch("/big").await.unwrap_err();
    assert_eq!(
        (error.code, error.message.as_str()),
        (codes::TOO_LARGE, "The extension is larger than 100 MB.")
    );
}

#[tokio::test]
async fn the_list_of_pairs_ends_after_20_pages_and_is_kept_for_a_day() {
    let (temp, signer) = (Temp::new(), Signer::new());
    let package = signer.crx(&zip(&[("manifest.json", &manifest(""))]));
    let pages = Arc::new(AtomicUsize::new(0));
    let count = pages.clone();
    let extensions = open(&temp.0, move |url| {
        if url.contains("browser-mappings") {
            count.fetch_add(1, Ordering::Relaxed);
            br#"{"next":"https://services.addons.mozilla.org/browser-mappings","results":[]}"#
                .to_vec()
        } else if url.contains("/search/") {
            br#"{"results":[]}"#.to_vec()
        } else {
            package.clone()
        }
    });
    for _ in 0..2 {
        extensions.inspect(&signer.id, &Abort::new()).await.unwrap();
    }
    assert_eq!(pages.load(Ordering::Relaxed), 20);
}
