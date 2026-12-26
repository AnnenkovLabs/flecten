use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use fl_base::Abort;
use fl_base::paths::session_paths;
use fl_base::testing::temp_dir;
use fl_events::ToolResult;
use fl_events::page_command::{PageKind, PageRead, PageSearch};
use fl_ports::{PageAccess, PageArchive, PageSink};
use fl_store::pages::{InitialPages, SessionPages};
use serde_json::json;

use crate::support::text;

fn sink(
    cwd: &Path,
    secrets: &'static [&'static str],
    initial: Option<InitialPages>,
) -> SessionPages {
    let secrets = Arc::new(|| secrets.iter().map(|secret| (*secret).to_owned()).collect());
    SessionPages::new(session_paths(cwd, "s").unwrap(), secrets, initial)
}

async fn write(pages: &SessionPages, page: u32, summary: &str, transcript: Option<&str>) {
    let transcript = transcript.map(str::to_owned);
    pages
        .write(page, summary.to_owned(), transcript, Abort::new())
        .await
        .unwrap();
}

fn read(page: u64, kind: PageKind, offset: u64, limit: u64) -> PageRead {
    PageRead {
        page,
        kind: Some(kind),
        offset: Some(offset),
        limit: Some(limit),
    }
}

fn search(query: &str) -> PageSearch {
    PageSearch {
        query: query.to_owned(),
        page: None,
        limit: None,
    }
}

fn archive(pages: &SessionPages) -> Arc<dyn PageArchive> {
    pages.archive().unwrap()
}

fn error(result: ToolResult) -> String {
    assert!(!result.ok);
    result.error.unwrap()
}

#[tokio::test]
async fn pages_are_written_masked_and_found_after_a_restart() {
    let dir = temp_dir();
    let known: &'static [&'static str] = &["opaque-provider-key"];
    let pages = sink(&dir, known, None);
    let lines: Vec<String> = (1..=300).map(|number| format!("line {number}")).collect();
    let transcript = format!("{}\nopaque-provider-key and Asteria", lines.join("\n"));
    write(&pages, 1, "# Page 1", Some(&transcript)).await;
    write(&pages, 2, "legacy Asteria", None).await;

    let pages = sink(&dir, &[], None);
    assert_eq!(pages.count().await.unwrap(), 2);
    let folder = session_paths(&dir, "s").unwrap().pages;
    assert!(!text(&folder.join("1.transcript.md")).contains("opaque-provider-key"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(folder.join("1.md"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let archive = archive(&pages);
    let list = archive.list(None).await;
    assert_eq!(
        list.output,
        "- Page 1: summary and transcript\n- Page 2: summary (legacy summary only)"
    );
    assert_eq!(
        list.data,
        Some(json!({ "kind": "context_pages", "pages": [1, 2] }))
    );

    let part = archive
        .read(read(1, PageKind::Transcript, 2, 2), None)
        .await;
    assert_eq!(
        part.output,
        "2: line 2\n3: line 3\n[Showing lines 2-3 of 301; use offset=4 to continue.]"
    );
    assert_eq!(
        part.data,
        Some(
            json!({ "kind": "context_page", "page": 1, "document": "transcript", "totalLines": 301 })
        )
    );
    let past = archive
        .read(read(1, PageKind::Transcript, 400, 2), None)
        .await;
    assert_eq!(error(past), "Offset exceeds 301 archive lines");
    let found = archive.search(search("Asteria"), None).await;
    let rows: Vec<&str> = found.output.lines().collect();
    assert!(
        rows[0].starts_with("Page 1 transcript:301: ")
            && rows[1] == "Page 2 summary:1: legacy Asteria"
    );
    assert_eq!(
        archive.search(search("nothing"), None).await.output,
        "No archived matches for `nothing`."
    );
}

#[tokio::test]
async fn long_lines_and_many_matches_are_cut() {
    let dir = temp_dir();
    let pages = sink(&dir, &[], None);
    let line = format!("{}needle{}", "я".repeat(100), "x".repeat(40_000));
    write(&pages, 1, &vec!["needle"; 60].join("\n"), Some(&line)).await;
    let archive = archive(&pages);
    let found = archive
        .search(
            PageSearch {
                query: "needle".to_owned(),
                page: Some(1),
                limit: None,
            },
            None,
        )
        .await;
    assert_eq!(found.output.lines().count(), 51);
    assert!(
        found
            .output
            .ends_with("[More matches available; narrow query or select a page.]")
    );
    assert_eq!(
        found.data,
        Some(json!({ "kind": "context_search", "count": 50, "truncated": true }))
    );
    let clipped = archive
        .read(read(1, PageKind::Transcript, 1, 5), None)
        .await;
    assert!(clipped.output.ends_with(" [line clipped; use search]"));
    let excerpt = archive
        .search(
            PageSearch {
                query: "needle".to_owned(),
                page: Some(1),
                limit: Some(200),
            },
            None,
        )
        .await;
    let last = excerpt.output.lines().last().unwrap();
    assert!(last.starts_with(&format!("Page 1 transcript:1: ...{}needle", "я".repeat(80))));
}

#[tokio::test]
async fn an_aborted_or_empty_archive_has_no_pages() {
    let dir = temp_dir();
    let pages = sink(&dir, &[], None);
    let abort = Abort::new();
    abort.cancel();
    pages
        .write(
            1,
            "summary".to_owned(),
            Some("transcript".to_owned()),
            abort,
        )
        .await
        .unwrap_err();
    pages
        .write(0, String::new(), None, Abort::new())
        .await
        .unwrap_err();
    assert_eq!(pages.count().await.unwrap(), 0);
    assert_eq!(
        archive(&pages).list(None).await.output,
        "No readable archived pages yet."
    );
    assert!(
        !archive(&pages)
            .read(read(2, PageKind::Summary, 1, 1), None)
            .await
            .ok
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_never_leads_out_of_the_archive() {
    use std::os::unix::fs::symlink;
    let dir = temp_dir();
    let pages = sink(&dir, &[], None);
    write(&pages, 1, "summary", None).await;
    let folder = session_paths(&dir, "s").unwrap().pages;
    symlink(folder.join("1.md"), folder.join("2.md")).unwrap();
    let linked = archive(&pages)
        .read(read(2, PageKind::Summary, 1, 1), None)
        .await;
    assert_eq!(error(linked), "Page archive entries must be regular files");
    std::fs::rename(&folder, dir.join("outside")).unwrap();
    symlink(dir.join("outside"), &folder).unwrap();
    let moved = archive(&pages).list(None).await;
    assert_eq!(
        error(moved),
        "Page archive must remain inside its original session directory"
    );
}

#[tokio::test]
async fn denied_files_and_pages_of_other_branches_stay_hidden() {
    let dir = temp_dir();
    let pages = sink(&dir, &[], None);
    write(&pages, 1, "private summary", Some("private transcript")).await;
    write(&pages, 2, "hidden", None).await;
    let denied: PageAccess = Arc::new(|_| Box::pin(async { false }));
    let open = archive(&pages);
    assert_eq!(
        open.list(Some(denied.clone())).await.output,
        "No readable archived pages yet."
    );
    let refused = open
        .read(read(1, PageKind::Summary, 1, 1), Some(denied.clone()))
        .await;
    assert_eq!(error(refused), "Page archive read denied");
    assert_eq!(
        open.search(search("private"), Some(denied))
            .await
            .data
            .unwrap()["count"],
        0
    );

    let initial: InitialPages = Box::new(|| Box::pin(async { Ok(BTreeSet::from([1])) }));
    let scoped = sink(&dir, &[], Some(initial));
    let shown = archive(&scoped);
    assert_eq!(shown.list(None).await.data.unwrap()["pages"], json!([1]));
    let outside = shown.read(read(2, PageKind::Summary, 1, 1), None).await;
    assert_eq!(
        error(outside),
        "Page is outside the selected conversation branch"
    );
    assert_eq!(
        shown.search(search("hidden"), None).await.data.unwrap()["count"],
        0
    );
    write(&scoped, 3, "new page", None).await;
    assert_eq!(shown.list(None).await.data.unwrap()["pages"], json!([1, 3]));
    assert_eq!(scoped.count().await.unwrap(), 3);
}
