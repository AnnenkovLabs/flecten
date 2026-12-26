//! A shell script stands in for `gh`. It needs its own PATH, so the check of the watch runs in a
//! child of the test binary.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::Abort;
use fl_base::testing::temp_dir;
use fl_events::{Event, RoutedCommand};
use fl_git::github::{collect_news, read_pull_snapshot};
use fl_ports::GitHubRepo;
use fl_proto_services::git::Pull;
use fl_workspace::{PullLinkStore, PullWatch, PullWatchOptions, pull_key, pull_request_parts};
use serde_json::{Value, json};

const INSIDE: &str = "FL_WORKSPACE_FAKE_GH";

fn pull(updated_at: &str) -> Pull {
    serde_json::from_value(json!({
        "repo": "O/R", "number": 7, "title": "Update", "url": "https://github.com/o/r/pull/7",
        "author": "author", "state": "open", "draft": false, "head": "feature",
        "headSha": "1234567890", "base": "main", "checks": "none", "review": "none",
        "merge": "clean", "unresolved": 0, "insertions": 1, "deletions": 0,
        "updatedAt": updated_at
    }))
    .unwrap()
}

#[tokio::test]
async fn links_persist_and_an_unlinked_one_is_not_found_again() {
    let folder = temp_dir();
    let heard = Arc::new(Mutex::new(0));
    let count = heard.clone();
    let links = PullLinkStore::new(&folder, Arc::new(move |_| *count.lock().unwrap() += 1));
    links.link("__proto__", pull("2"), false).await.unwrap();
    links.link("__proto__", pull("1"), true).await.unwrap();
    assert_eq!(*heard.lock().unwrap(), 1);
    let reopened = PullLinkStore::new(&folder, Arc::new(|_| {}));
    assert_eq!(
        reopened.list().await.unwrap()["__proto__"][0].pull,
        pull("2")
    );
    reopened
        .unlink("__proto__", &pull_key("O/R", 7))
        .await
        .unwrap();
    let found = reopened.link("__proto__", pull("3"), true).await.unwrap();
    assert!(found.is_empty());

    let file = fl_base::paths::project_paths(&folder)
        .flecten
        .join("pulls.json");
    std::fs::write(&file, "broken").unwrap();
    let fresh = PullLinkStore::new(&folder, Arc::new(|_| {}));
    assert!(fresh.list().await.unwrap().is_empty());
    assert!(!file.exists());
}

#[test]
fn only_pull_request_links_are_read() {
    let parts = pull_request_parts("https://github.com/o/.github/pull/12").unwrap();
    assert_eq!((parts.repository.as_str(), parts.number), (".github", 12));
    for bad in [
        "http://github.com/o/r/pull/1",
        "https://evil.com/o/r/pull/1",
        "https://u@github.com/o/r/pull/1",
        "https://github.com/o/r/issues/1",
        "https://github.com/o/r/pull/0",
        "https://github.com/o/r/pull/1/files",
    ] {
        assert!(pull_request_parts(bad).is_err(), "{bad}");
    }
}

fn detail(failing: bool) -> Value {
    let empty = json!({ "totalCount": 0, "nodes": [] });
    let (status, conclusion) = if failing {
        ("COMPLETED", json!("FAILURE"))
    } else {
        ("IN_PROGRESS", Value::Null)
    };
    json!({ "data": {
        "viewer": { "login": "me" },
        "repository": {
            "mergeCommitAllowed": true, "squashMergeAllowed": true, "rebaseMergeAllowed": false,
            "viewerDefaultMergeMethod": "SQUASH", "viewerPermission": "WRITE",
            "pullRequest": {
                "id": "pull-7", "number": 7, "title": "Update",
                "url": "https://github.com/o/r/pull/7", "state": "OPEN", "isDraft": false,
                "headRefName": "feature", "headRefOid": "1234567890", "baseRefName": "main",
                "author": { "login": "author" }, "reviewDecision": "REVIEW_REQUIRED",
                "mergeable": "MERGEABLE", "mergeStateStatus": "UNSTABLE", "additions": 4,
                "deletions": 2, "updatedAt": "2026-12-23T12:00:00Z",
                "repository": { "nameWithOwner": "o/r" },
                "headRepository": { "nameWithOwner": "o/r" },
                "body": "", "autoMergeRequest": null, "labels": empty, "reviewRequests": empty,
                "commits": { "nodes": [{ "commit": { "statusCheckRollup": { "contexts": {
                    "totalCount": 1, "pageInfo": { "endCursor": null, "hasNextPage": false },
                    "nodes": [{
                        "__typename": "CheckRun", "id": "check-1", "name": "build",
                        "status": status, "conclusion": conclusion, "isRequired": true,
                        "checkSuite": null
                    }]
                } } } }] },
                "reviewThreads": empty, "reviews": empty, "comments": empty
            }
        }
    } })
}

#[test]
fn watch_wakes_a_chat_through_gh() {
    let folder = temp_dir();
    std::fs::write(folder.join("detail.json"), detail(false).to_string()).unwrap();
    std::fs::write(folder.join("failed.json"), detail(true).to_string()).unwrap();
    let dir = folder.display();
    let script = format!(
        "#!/bin/sh\n[ \"$1\" = auth ] && exit 0\ncat > /dev/null\n\
         printf 'HTTP/2.0 200 OK\\r\\nContent-Type: application/json\\r\\n\\r\\n'\n\
         cat '{dir}/detail.json'\n"
    );
    let gh = folder.join("gh");
    std::fs::write(&gh, script).unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = std::env::var("PATH").unwrap_or_default();
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "pulls::inside_fake_gh",
            "--ignored",
            "--nocapture",
        ])
        .env("PATH", format!("{dir}:{path}"))
        .env(INSIDE, &*folder)
        .status()
        .unwrap();
    assert!(status.success());
}

async fn sent_once(sent: &Mutex<Vec<RoutedCommand>>) {
    for _ in 0..300 {
        if !sent.lock().unwrap().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the chat was not woken");
}

#[tokio::test]
#[ignore = "run by watch_wakes_a_chat_through_gh with its own PATH"]
async fn inside_fake_gh() {
    let Some(folder) = std::env::var_os(INSIDE).map(PathBuf::from) else {
        return;
    };
    let folder: &Path = &folder;
    let repo = GitHubRepo {
        cwd: folder.to_owned(),
        host: "github.com".into(),
        repo: "o/r".into(),
        head_repo: None,
    };
    let snapshot = read_pull_snapshot(&repo, 7, &Abort::new()).await.unwrap();
    let links = PullLinkStore::new(folder, Arc::new(|_| {}));
    let key = pull_key("o/r", 7);
    links
        .link("s_chat", snapshot.detail.pull.clone(), false)
        .await
        .unwrap();
    let seen = collect_news(
        None,
        &snapshot.detail,
        &snapshot.viewer,
        &snapshot.associations,
        true,
    )
    .seen;
    let watched = Box::new(move |link: &mut fl_workspace::StoredLink| {
        link.watching = true;
        link.seen = Some(seen);
    });
    links.update("s_chat", &key, watched).await.unwrap();
    std::fs::copy(folder.join("failed.json"), folder.join("detail.json")).unwrap();

    let busy = Arc::new(Mutex::new(true));
    let sent = Arc::new(Mutex::new(Vec::new()));
    let (working, runs) = (busy.clone(), sent.clone());
    let watch = PullWatch::new(PullWatchOptions {
        project: folder.to_owned(),
        links,
        trusted: Arc::new(|| true),
        busy: Arc::new(move |_| {
            let busy = *working.lock().unwrap();
            Box::pin(async move { Ok(busy) })
        }),
        send: Arc::new(move |command| {
            runs.lock().unwrap().push(command);
            Box::pin(async { Ok(()) })
        }),
        suppress_end: Arc::new(|_, _| false),
        error: Arc::new(|error| panic!("{}", error.message)),
    });
    watch.poll().await.unwrap();
    assert!(sent.lock().unwrap().is_empty());
    *busy.lock().unwrap() = false;
    let finished: Event = serde_json::from_value(json!({
        "type": "session.finished", "sessionId": "s_chat",
        "result": { "sessionId": "s_chat", "pass": true, "stopReason": "done", "summary": "", "turns": 1,
            "usage": serde_json::to_value(fl_events::usage::Usage::default()).unwrap() }
    }))
    .unwrap();
    watch.note(&finished);
    sent_once(&sent).await;
    watch.poll().await.unwrap();
    let sent = std::mem::take(&mut *sent.lock().unwrap());
    assert_eq!(sent.len(), 1);
    let fl_events::Command::Run(run) = &sent[0].command else {
        panic!("not a run");
    };
    assert!(run.internal);
    assert!(
        run.prompt.contains("- Check \"build\" failed on 1234567."),
        "{}",
        run.prompt
    );
    watch.dispose().await;
}
