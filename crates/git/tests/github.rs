//! A shell script stands in for `gh`. It needs its own PATH, so the checks run in a child of the
//! test binary.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;

use fl_base::Abort;
use fl_base::testing::temp_dir;
use fl_git::github::{FailureKind, access, act, failure_kind, read_pull_snapshot};
use fl_ports::GitHubRepo;
use fl_proto_services::git::{
    GitHubAccess, MergeMethod, PullAct, PullCheckState, PullChecks, PullOperation,
};
use serde_json::json;

const INSIDE: &str = "FL_GIT_FAKE_GH";

#[test]
fn works_through_gh() {
    let folder = temp_dir();
    let comment = json!({
        "id": "comment-1", "author": { "login": "reviewer", "__typename": "User" },
        "authorAssociation": "MEMBER", "url": "https://github.com/o/r/pull/7#r1",
        "body": "Please try this.", "createdAt": "2026-12-23T12:00:00Z",
        "updatedAt": "2026-12-23T12:00:00Z"
    });
    let list = |nodes: serde_json::Value| json!({ "totalCount": 1, "nodes": nodes });
    let empty = json!({ "totalCount": 0, "nodes": [] });
    let detail = json!({ "data": {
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
                        "status": "COMPLETED", "conclusion": "FAILURE", "isRequired": true,
                        "checkSuite": { "workflowRun": {
                            "url": "https://github.com/o/r/actions/runs/55" } }
                    }]
                } } } }] },
                "reviewThreads": list(json!([{
                    "id": "thread-1", "path": "a.rs", "line": 3, "isResolved": false,
                    "isOutdated": false, "firstComment": { "nodes": [{ "diffHunk": "@@" }] },
                    "comments": list(json!([comment]))
                }])),
                "reviews": empty, "comments": empty
            }
        }
    } });
    std::fs::write(folder.join("detail.json"), detail.to_string()).unwrap();
    let dir = folder.display();
    // A rerun is answered with 201 and an empty object.
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> '{dir}/calls'\n[ \"$1\" = auth ] && exit 0\ncat > /dev/null\n\
         printf 'HTTP/2.0 200 OK\\r\\nContent-Type: application/json\\r\\n\\r\\n'\n\
         case \"$*\" in *graphql*) cat '{dir}/detail.json';; *) printf '{{}}';; esac\n"
    );
    let gh = folder.join("gh");
    std::fs::write(&gh, script).unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = std::env::var("PATH").unwrap_or_default();
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "github::inside_fake_gh",
            "--ignored",
            "--nocapture",
        ])
        .env("PATH", format!("{dir}:{path}"))
        .env(INSIDE, &*folder)
        .status()
        .unwrap();
    assert!(status.success());
}

#[tokio::test]
#[ignore = "run by works_through_gh with its own PATH"]
async fn inside_fake_gh() {
    let Some(folder) = std::env::var_os(INSIDE).map(PathBuf::from) else {
        return;
    };
    let repo = GitHubRepo {
        cwd: folder.clone(),
        host: "github.com".into(),
        repo: "o/r".into(),
        head_repo: None,
    };
    let signal = Abort::new();

    let ready = access(Some("github.com"), Some(&folder), true, &signal)
        .await
        .unwrap();
    assert_eq!(ready, GitHubAccess::Ready);
    let none = access(None, None, true, &signal).await.unwrap();
    assert_eq!(none, GitHubAccess::OtherHost);

    let snapshot = read_pull_snapshot(&repo, 7, &signal).await.unwrap();
    let detail = &snapshot.detail;
    assert_eq!(detail.pull.checks, PullChecks::Failing);
    assert_eq!(detail.checks[0].state, PullCheckState::Failed);
    assert_eq!(detail.methods, [MergeMethod::Squash, MergeMethod::Merge]);
    assert_eq!(detail.pull.unresolved, 1);
    assert_eq!(snapshot.workflows["check-1"].id, "55");
    assert!(snapshot.associations.contains_key("comment-1"));

    let ask = |operation| PullAct {
        session_id: None,
        number: 7,
        operation,
    };
    let stale = ask(PullOperation::Merge {
        method: MergeMethod::Squash,
        head_sha: "old".into(),
        auto: None,
    });
    let error = act(&repo, &stale, &signal).await.unwrap_err();
    assert_eq!(failure_kind(&error), Some(FailureKind::Invalid));
    assert!(
        error.message.starts_with("New commits arrived"),
        "{}",
        error.message
    );

    act(&repo, &ask(PullOperation::Rerun { check: None }), &signal)
        .await
        .unwrap();
    let calls = std::fs::read_to_string(folder.join("calls")).unwrap();
    assert!(calls.contains("repos/o/r/actions/runs/55/rerun-failed-jobs"));
    assert!(!calls.contains("merge"));
}
