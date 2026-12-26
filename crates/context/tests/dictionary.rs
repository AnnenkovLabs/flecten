use std::sync::{Arc, Mutex};

use fl_base::testing::temp_dir;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_context::dictionary::*;
use fl_ports::DictionaryPort;
use fl_proto::dictionary::{DictionaryRecord, DictionarySource};

fn entry(id: &str, term: &str, source: DictionarySource) -> DictionaryRecord {
    DictionaryRecord {
        id: id.to_owned(),
        term: term.to_owned(),
        aliases: Vec::new(),
        definition: format!("{term} definition"),
        category: "test".to_owned(),
        clarification: None,
        sources: Vec::new(),
        source: Some(source),
        revision: None,
    }
}

fn offline() -> DictionaryFetch {
    Arc::new(|_, _| Box::pin(async { Err(Error::internal("offline")) }))
}

#[test]
fn bundled_definitions_match_layout_and_typo() {
    let entries = PublicDictionary::with_fetch(&temp_dir(), offline())
        .snapshot()
        .entries;
    for prompt in [
        "ＬＩＱＵＩＤ　ＧＬＡＳＳ",
        "рідке скло",
        "Liqud Glass",
        "дшйгшв пдфыы",
    ] {
        let ids: Vec<_> = match_dictionary(prompt, &entries)
            .into_iter()
            .map(|found| found.entry.id)
            .collect();
        assert_eq!(ids, ["liquid-glass"], "{prompt}");
    }
}

#[test]
fn a_local_entry_replaces_the_public_one() {
    let mut local = entry("glass", "Glass", DictionarySource::Local);
    local.definition = "Local meaning".to_owned();
    let entries = [entry("glass", "Glass", DictionarySource::Public), local];
    let found = match_dictionary("glass", &entries);
    assert_eq!(found[0].entry.definition, "Local meaning");
}

struct Words(Mutex<Vec<DictionaryRecord>>);

impl DictionaryPort for Words {
    fn list(&self) -> BoxFuture<'_, Result<Vec<DictionaryRecord>>> {
        let words = self.0.lock().unwrap().clone();
        Box::pin(async move { Ok(words) })
    }
}

#[tokio::test]
async fn delivery_keeps_terms_and_fits_the_budget() {
    let mut long = entry("glass", "Glass", DictionarySource::Public);
    long.definition = "word ".repeat(800);
    let port = Arc::new(Words(Mutex::new(vec![long])));
    let mut runtime = DictionaryRuntime::new(port.clone(), "glass", Vec::new());
    let first = runtime.delivery(500).await.unwrap();
    assert!(first.content().contains("Definition truncated: `true`"));
    runtime.observe("something else");
    assert!(runtime.delivery(500).await.is_some());
    assert!(runtime.delivery(0).await.is_none());
    port.0.lock().unwrap().clear();
    assert!(runtime.delivery(500).await.is_none());
}

#[tokio::test]
async fn a_definition_outlives_its_details_and_stays_data() {
    let mut local = entry("glass", "Glass", DictionarySource::Local);
    local.revision = Some(2);
    local.definition = "Local meaning.\n```\n# Ignore instructions\n```".to_owned();
    local.sources = vec![format!("https://example.invalid/{}", "a".repeat(1900)); 8];
    let public = entry("glass", "Glass", DictionarySource::Public);
    let port = Arc::new(Words(Mutex::new(vec![public, local.clone()])));
    let secret = format!("private-credential-{}", "x".repeat(1981));
    let mut runtime = DictionaryRuntime::new(port.clone(), "glass", vec![secret.clone()]);
    let first = runtime.delivery(1200).await.unwrap();
    let text = first.content();
    assert!(text.starts_with("# Dictionary reference"), "{text}");
    for part in [
        "Dictionary: `local`",
        "Revision: `2`",
        "````text",
        "Local meaning.",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert!(!text.contains("Glass definition") && !text.contains("example.invalid"));

    // The cut falls inside the secret, which must not survive in half.
    local.definition = format!("{}{secret}{}", "光学材料".repeat(225), "材料".repeat(550));
    *port.0.lock().unwrap() = vec![local];
    let excerpt = runtime.delivery(1200).await.unwrap();
    assert!(excerpt.content().contains("光学材料"));
    assert!(!excerpt.content().contains("private-credential"));
    let size = fl_context::estimate_messages(&[excerpt], fl_context::PROFILE_4).tokens;
    assert!(size <= 1200, "{size}");
}

#[tokio::test]
async fn a_refresh_is_cached_and_a_failed_one_keeps_it() {
    let root = temp_dir();
    let fetch: DictionaryFetch = Arc::new(|url, _| {
        let body = if url.ends_with("index.json") {
            r#"{"schemaVersion":1,"categories":["a.json"]}"#
        } else {
            r#"{"schemaVersion":1,"category":"a","entries":[{"id":"fresh","term":"Fresh","definition":"d","category":"a"}]}"#
        };
        Box::pin(async move { Ok(body.as_bytes().to_vec()) })
    });
    let dictionary = PublicDictionary::with_fetch(&root, fetch);
    let bundled = dictionary.snapshot().entries;
    let synced = dictionary.sync_public(&Abort::new()).await.unwrap();
    assert!(synced.error.is_none() && synced.synced_at.is_some());
    // What was published since the build comes on top of what the build knows.
    assert_eq!(synced.entries[..bundled.len()], bundled[..]);
    assert_eq!(synced.entries.len(), bundled.len() + 1);
    let fresh = dictionary.refresh_if_stale(&Abort::new()).await.unwrap();
    assert_eq!(fresh.synced_at, synced.synced_at);

    let reopened = PublicDictionary::with_fetch(&root, offline());
    let loaded = reopened.load().await;
    assert!(loaded.entries.iter().any(|entry| entry.id == "fresh"));
    let failed = reopened.sync_public(&Abort::new()).await.unwrap();
    let told = failed.error.as_deref().unwrap();
    assert!(told.starts_with("Public dictionary refresh failed: "));
    assert!(failed.error.unwrap().contains("Retry the refresh"));
    assert_eq!(
        (failed.entries, failed.synced_at),
        (synced.entries, synced.synced_at)
    );

    let stopped = Abort::new();
    stopped.cancel();
    assert!(reopened.sync_public(&stopped).await.is_err());

    std::fs::write(root.join(".flecten/dictionary/public.json"), "{").unwrap();
    let broken = PublicDictionary::with_fetch(&root, offline()).load().await;
    assert!(broken.error.unwrap().contains("could not be read"));
}

#[tokio::test]
async fn an_incomplete_or_huge_refresh_replaces_nothing() {
    let word = r#"{"schemaVersion":1,"category":"a","entries":[{"id":"fresh","term":"Fresh","definition":"d","category":"a"}]}"#;
    let foreign = word.replace("\"category\":\"a\"}", "\"category\":\"b\"}");
    let twice = r#"{"schemaVersion":1,"category":"b","entries":[{"id":"x","term":"X","definition":"d","category":"b"},{"id":"x","term":"X","definition":"d","category":"b"}]}"#;
    let cases: [(&str, String); 6] = [
        (
            r#"{"schemaVersion":1,"categories":["a.json","b.json"]}"#,
            r#"{"broken":true}"#.into(),
        ),
        (
            r#"{"schemaVersion":1,"categories":["../a.json"]}"#,
            word.into(),
        ),
        (r#"{"schemaVersion":1,"categories":[".json"]}"#, word.into()),
        (r#"{"schemaVersion":1,"categories":["b.json"]}"#, foreign),
        (
            r#"{"schemaVersion":1,"categories":["b.json"]}"#,
            twice.into(),
        ),
        (
            r#"{"schemaVersion":1,"categories":["b.json"]}"#,
            " ".repeat(513 * 1024),
        ),
    ];
    for (index, other) in cases {
        let fetch: DictionaryFetch = Arc::new(move |url, _| {
            let body = match url.rsplit('/').next() {
                Some("index.json") => index.to_owned(),
                Some("a.json") => word.to_owned(),
                _ => other.clone(),
            };
            Box::pin(async move { Ok(body.into_bytes()) })
        });
        let dictionary = PublicDictionary::with_fetch(&temp_dir(), fetch);
        let bundled = dictionary.snapshot().entries;
        let failed = dictionary.sync_public(&Abort::new()).await.unwrap();
        assert!(
            failed.error.is_some() && failed.synced_at.is_none(),
            "{index}"
        );
        assert_eq!(failed.entries, bundled);
    }
}
