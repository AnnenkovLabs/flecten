use std::fs;

use fl_base::Abort;
use fl_browser_extensions::Choice;
use serde_json::json;

use crate::common::bench;

#[tokio::test(flavor = "multi_thread")]
async fn an_extension_comes_and_goes_in_the_running_chrome() {
    let Some(bench) = bench(&[("/", "<title>Plain</title>")]).await else {
        return;
    };
    let folder = bench.dir.join("source");
    fs::create_dir_all(&folder).unwrap();
    let manifest = json!({
        "manifest_version": 3, "name": "Marker", "version": "1.0",
        "action": { "default_popup": "popup.html" },
        "content_scripts": [{ "matches": ["<all_urls>"], "js": ["mark.js"] }],
    });
    fs::write(folder.join("manifest.json"), manifest.to_string()).unwrap();
    fs::write(folder.join("popup.html"), "<title>Popup</title>").unwrap();
    fs::write(folder.join("mark.js"), "document.title = 'Marked';").unwrap();

    let extensions = &bench.service.extensions;
    // Without a running Chrome it is only stored.
    let from = folder.to_string_lossy();
    let choice = Choice::default();
    let installed = extensions
        .install(&from, &Abort::new(), choice)
        .await
        .unwrap();
    let id = installed.extension.id;
    let missing = extensions.page_url(&id, false).await.unwrap_err();
    assert_eq!(
        missing.message,
        "Marker is not loaded in the running browser."
    );
    bench.open("a", bench.url("/")).await;
    assert!(bench.look("a").await.contains("Title: Marked"));
    let popup = extensions.page_url(&id, false).await.unwrap();
    bench.go("a", popup).await;
    assert!(bench.look("a").await.contains("Title: Popup"));

    extensions.enable(&id, false).await.unwrap();
    bench.go("a", bench.url("/")).await;
    assert!(bench.look("a").await.contains("Title: Plain"));
    bench.dispose().await;
}
