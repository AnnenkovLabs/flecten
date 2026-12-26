//! The visited pages.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use fl_base::testing::temp_dir;
use fl_browser_vault::{History, VisitQuery};
use fl_proto_services::browser::VisitBy;

fn history(dir: &std::path::Path, days: &Arc<AtomicU32>) -> History {
    let days = days.clone();
    History::new(
        dir,
        Arc::new(move || Box::pin(std::future::ready(Ok(days.load(Ordering::Relaxed))))),
    )
}

async fn add(history: &History, url: &str, title: &str) {
    history.add(url, title, "s", VisitBy::Agent).await.unwrap();
}

async fn urls(history: &History, query: VisitQuery) -> Vec<String> {
    history
        .list(query)
        .await
        .unwrap()
        .into_iter()
        .map(|visit| visit.url)
        .collect()
}

#[tokio::test]
async fn secrets_are_replaced_reloads_skipped_and_a_torn_line_passed_over() {
    let dir = temp_dir();
    let history = history(&dir, &Arc::new(30.into()));
    let url = "https://me:pw@a.test/back?code=abc&q=cats#access_token=xyz&state=1";
    for url in [url, url, "about:blank"] {
        add(&history, url, "Page").await;
    }
    let path = dir.join("history.jsonl");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text + "{\"id\":\"cut\n").unwrap();
    add(&history, "https://b.test/", "Bees").await;
    let kept = "https://a.test/back?code=hidden&q=cats#access_token=hidden&state=1";
    assert_eq!(
        urls(&history, VisitQuery::default()).await,
        ["https://b.test/", kept]
    );
    #[cfg(unix)]
    assert_eq!(crate::common::mode(&path), 0o600);
    let find = VisitQuery {
        find: Some("bees".to_owned()),
        ..VisitQuery::default()
    };
    let found = history.list(find).await.unwrap();
    assert_eq!(found.len(), 1);
    history.remove(vec![found[0].id.clone()]).await.unwrap();
    assert_eq!(urls(&history, VisitQuery::default()).await, [kept]);
    history.clear(0).await.unwrap();
    assert!(urls(&history, VisitQuery::default()).await.is_empty());
    assert!(!path.exists());
}

#[tokio::test]
async fn zero_days_keeps_nothing_and_the_setting_is_read_when_it_is_used() {
    let dir = temp_dir();
    let days = Arc::new(AtomicU32::new(30));
    let history = history(&dir, &days);
    add(&history, "https://a.test/", "Page").await;
    days.store(0, Ordering::Relaxed);
    add(&history, "https://b.test/", "Page").await;
    assert!(urls(&history, VisitQuery::default()).await.is_empty());
    history.prune().await.unwrap();
    days.store(30, Ordering::Relaxed);
    assert!(urls(&history, VisitQuery::default()).await.is_empty());
}
