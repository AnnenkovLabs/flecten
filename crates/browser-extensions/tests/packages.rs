//! Signed packages, updates, adaptation and files written before.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use fl_base::{Abort, json};
use fl_browser_extensions::{Choice, Chrome, Extensions, read_crx};
use fl_proto_services::browser_extensions::{BrowserMode, ExtensionMatch};
use serde_json::{Value, json};

use crate::fixtures::*;

fn read(path: impl AsRef<Path>) -> Value {
    json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn modes(choice: &[BrowserMode], other: Option<&str>) -> Choice {
    Choice {
        modes: (!choice.is_empty()).then(|| choice.to_vec()),
        other: other.map(str::to_owned),
    }
}

#[tokio::test]
async fn a_store_package_is_unpacked_under_its_id_and_updated() {
    let (temp, signer) = (Temp::new(), Arc::new(Signer::new()));
    let permissions = Arc::new(Mutex::new(r#""tabs","storage""#));
    let (packer, now) = (signer.clone(), permissions.clone());
    let chrome = Arc::new(Loads::default());
    let store = Store(Box::new(move |url| {
        if url.contains("mozilla") {
            return br#"{"next":null,"results":[]}"#.to_vec();
        }
        // Chrome's JSON files may carry comments.
        let text = format!(
            "\u{feff}// built\n{}",
            manifest(&format!(
                r#""default_locale":"en","permissions":[{}],"content_scripts":[{{"matches":["*://*.github.com/*"],"js":["c.js"]}}],"action":{{"default_popup":"/popup.html"}},"icons":{{"16":"a.png","256":"b.png"}}"#,
                now.lock().unwrap()
            ))
        );
        packer.crx(&zip(&[
            ("manifest.json", &text),
            (
                "_locales/en/messages.json",
                r#"{"Title":{"message":"Octo"}}"#,
            ),
            ("_metadata/verified_contents.json", "[]"),
            ("popup.html", "<h1>Hi</h1>"),
            ("a.png", "small"),
            ("b.png", "large"),
        ]))
    }));
    let extensions = Extensions::new(&temp.0, Arc::new(store), chrome.clone() as Arc<dyn Chrome>);
    let signal = Abort::new();
    let address = format!("https://chromewebstore.google.com/detail/x/{}", signer.id);
    let seen = extensions.inspect(&address, &signal).await.unwrap();
    assert_eq!(seen.extension.name, "Octo");
    assert_eq!(
        seen.extension.icon.as_deref(),
        Some("data:image/png;base64,c21hbGw=")
    );
    assert!(seen.adaptable);
    let build = &seen.extension.builds[0];
    assert!(build.has_popup && !build.has_options);
    assert_eq!(
        serde_json::to_value(&build.permissions).unwrap(),
        json!([{"id":"sites","sites":["*.github.com"]},{"id":"tabs"}])
    );
    assert!(extensions.list().unwrap().is_empty());

    let only = modes(&[BrowserMode::Devtools], None);
    extensions.install(&signer.id, &signal, only).await.unwrap();
    let path = temp.0.join("extensions").join(&signer.id).join("devtools");
    assert!(!path.join("_metadata").exists());
    let written = read(path.join("manifest.json"));
    assert_eq!(written["incognito"], "split");
    assert!(written["key"].as_str().is_some_and(|key| key.len() > 100));
    assert_eq!(
        extensions.page_url(&signer.id, false).await.unwrap(),
        format!("chrome-extension://run-{}/popup.html", signer.id)
    );
    let error = extensions.page_url(&signer.id, true).await.unwrap_err();
    assert_eq!(error.message, "Octo has no options page.");

    *permissions.lock().unwrap() = r#""tabs","history""#;
    let updated = extensions
        .update(&signer.id, &signal)
        .await
        .unwrap()
        .extension;
    assert!(!updated.enabled);
    let added = updated.builds[0].added_permissions.clone().unwrap();
    assert_eq!(
        serde_json::to_value(added).unwrap(),
        json!([{"id":"history"}])
    );
    assert_eq!(chrome.0.lock().unwrap().last().unwrap().1, None);
    let on = extensions.enable(&signer.id, true).await.unwrap();
    assert!(on.builds[0].added_permissions.is_none());
    assert_eq!(extensions.chrome_loads().unwrap().len(), 1);
    extensions.remove(&signer.id).await.unwrap();
    assert!(!temp.0.join("extensions").join(&signer.id).exists());
    let left = fs::read_dir(temp.0.join("extensions")).unwrap();
    assert!(
        left.flatten()
            .all(|entry| !entry.file_name().to_string_lossy().starts_with(".staging"))
    );
}

#[tokio::test]
async fn a_changed_package_another_id_and_a_path_out_are_refused() {
    let signer = Signer::new();
    let good = signer.crx(&zip(&[("manifest.json", &manifest(""))]));
    let mut changed = good.clone();
    let at = changed.len() - 30;
    changed[at] ^= 1;
    let escaping = signer.crx(&zip(&[
        ("manifest.json", &manifest("")),
        ("../../out.js", "1"),
    ]));
    let other = "a".repeat(32);
    let cases = [
        (changed, signer.id.clone(), "signature does not match"),
        (good.clone(), other, "another extension"),
        (escaping, signer.id.clone(), "Unsafe path"),
        (
            b"Cr24\x03\0\0\0\xff\xff\xff\xff".to_vec(),
            signer.id.clone(),
            "not a CRX3",
        ),
        (Vec::new(), signer.id.clone(), "no extension with this id"),
    ];
    for (package, id, expected) in cases {
        let temp = Temp::new();
        let extensions = open(&temp.0, move |_| package.clone());
        let error = extensions
            .install(&id, &Abort::new(), Choice::default())
            .await
            .unwrap_err();
        assert!(error.message.contains(expected), "{}", error.message);
        assert!(!temp.0.join("out.js").exists());
        assert!(extensions.list().unwrap().is_empty());
    }
    // Every cut of a package is refused without a panic.
    for length in 0..good.len().min(300) {
        assert!(read_crx(&good[..length]).is_err());
    }
}

#[tokio::test]
async fn a_package_without_a_pair_is_adapted_both_ways() {
    let temp = Temp::new();
    let folder = |name: &str, text: String| {
        let path = temp.0.join(name);
        fs::create_dir_all(path.join(".git")).unwrap();
        fs::write(path.join("manifest.json"), text).unwrap();
        fs::write(path.join(".git/config"), "x").unwrap();
        path.to_string_lossy().into_owned()
    };
    let plain = folder(
        "plain",
        manifest(
            r#""update_url":"https://x.invalid","options_page":"o.html","background":{"service_worker":"bg.js"}"#,
        ),
    );
    let extensions = open(&temp.0.join("p"), |_| unreachable!());
    let signal = Abort::new();
    let chrome_only = modes(&[BrowserMode::Devtools], None);
    let id = extensions
        .install(&plain, &signal, chrome_only)
        .await
        .unwrap()
        .extension
        .id;
    assert!(id.starts_with("folder-") && id.len() == 23);
    let both = extensions
        .pair(&id, "adapt", &signal)
        .await
        .unwrap()
        .extension;
    let matches: Vec<_> = both.builds.iter().map(|b| b.match_).collect();
    assert_eq!(matches, [ExtensionMatch::Adapted, ExtensionMatch::Original]);
    let root = temp.0.join("p/extensions").join(&id);
    assert!(!root.join("devtools/.git").exists());
    let fox = read(root.join("browse/manifest.json"));
    assert_eq!(fox["background"], json!({"scripts":["bg.js"]}));
    assert_eq!(
        fox["browser_specific_settings"]["gecko"]["id"],
        format!("{id}@adapted.flecten")
    );
    assert_eq!(fox["options_ui"]["page"], "o.html");
    for key in ["update_url", "incognito", "options_page", "key"] {
        assert_eq!(fox.get(key), None, "{key}");
    }
    let again = extensions.pair(&id, "adapt", &signal).await.unwrap_err();
    assert!(again.message.ends_with("already runs in both browsers."));

    let old = folder(
        "old",
        manifest(
            r#""background":{"scripts":["a.js","b.js"]},"browser_specific_settings":{"gecko":{"id":"old@b.invalid"}}"#,
        ),
    );
    let moved = extensions
        .install(&old, &signal, modes(&[], Some("adapt")))
        .await
        .unwrap()
        .extension;
    let found: Vec<_> = moved.builds.iter().map(|b| (b.mode, b.match_)).collect();
    assert_eq!(
        found,
        [
            (BrowserMode::Browse, ExtensionMatch::Original),
            (BrowserMode::Devtools, ExtensionMatch::Adapted)
        ]
    );
    let worker = temp
        .0
        .join("p/extensions/old@b.invalid/devtools/flecten-worker.js");
    assert_eq!(
        fs::read_to_string(worker).unwrap(),
        "importScripts(\"/a.js\", \"/b.js\");\n"
    );
}

#[tokio::test]
async fn a_bad_manifest_names_the_field() {
    for (text, expected) in [
        (
            r#"{"manifest_version":4,"name":"a","version":"1"}"#.to_owned(),
            "manifest_version",
        ),
        (r#"{"manifest_version":3,"version":"1"}"#.to_owned(), "name"),
        (
            manifest(r#""content_scripts":[{"matches":[1]}]"#),
            "content_scripts.0.matches.0",
        ),
        (
            manifest(&format!(r#""description":"{}""#, "x".repeat(2_001))),
            "description",
        ),
    ] {
        let temp = Temp::new();
        fs::write(temp.0.join("manifest.json"), text).unwrap();
        let extensions = open(&temp.0.join("p"), |_| unreachable!());
        let from = temp.0.to_string_lossy().into_owned();
        let error = extensions.inspect(&from, &Abort::new()).await.unwrap_err();
        assert!(error.message.contains(expected), "{}", error.message);
    }
}

#[tokio::test]
async fn files_written_before_are_read_and_written_back() {
    let temp = Temp::new();
    let root = temp.0.join("extensions");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("index.json"), include_str!("fixtures/index.json")).unwrap();
    fs::write(root.join("pairs.json"), include_str!("fixtures/pairs.json")).unwrap();
    let extensions = open(&temp.0, |_| unreachable!());
    let list = extensions.list().unwrap();
    assert_eq!(list[0].name, "Invented");
    extensions.enable(&list[0].id, false).await.unwrap();
    let mut expected: Value = json::from_str(include_str!("fixtures/index.json")).unwrap();
    expected["extensions"][0]["enabled"] = false.into();
    assert_eq!(read(root.join("index.json")), expected);
}

#[test]
fn a_package_with_an_rsa_proof_is_verified() {
    let file = include_bytes!("fixtures/rsa.crx");
    assert_eq!(read_crx(file).unwrap().id, include_str!("fixtures/rsa.id"));
    let mut changed = file.to_vec();
    *changed.last_mut().unwrap() ^= 1;
    assert!(read_crx(&changed).is_err());
}
