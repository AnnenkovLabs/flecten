//! What the answers of GitHub become, and what is sent back. The checks run in a child of the test
//! binary whose `gh` is a script.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use fl_base::Abort;
use fl_base::testing::temp_dir;
use fl_git::github::{OpenPullOptions, access, act, open_pull, read_pull_snapshot};
use fl_ports::GitHubRepo;
use fl_proto_services::git::{GitHubAccess, MergeMethod, PullAct, PullOperation};
use serde_json::{Value, json};

const INSIDE: &str = "FL_GIT_GH_ANSWERS";

fn pull(head_repository: &str) -> Value {
    json!({
        "id": "pull-7", "number": 7, "title": "Update the app", "url": "https://github.com/o/r/pull/7",
        "state": "OPEN", "isDraft": false, "headRefName": "feature", "headRefOid": "1234567890",
        "baseRefName": "main", "author": { "login": "author" }, "reviewDecision": "REVIEW_REQUIRED",
        "mergeable": "MERGEABLE", "mergeStateStatus": "UNSTABLE", "additions": 4, "deletions": 2,
        "updatedAt": "2026-12-23T12:00:00Z", "repository": { "nameWithOwner": "o/r" },
        "headRepository": { "nameWithOwner": head_repository },
    })
}

fn with(mut value: Value, more: Value) -> Value {
    value
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    value
}

fn rollup(contexts: Value) -> Value {
    json!({ "nodes": [{ "commit": { "statusCheckRollup": { "contexts": contexts } } }] })
}

/// Runs a test of this file in a child that finds `gh` only in `path`.
fn inside(test: &str, folder: &Path, path: &str) {
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &format!("github_answers::{test}"),
            "--ignored",
            "--nocapture",
        ])
        .env("PATH", path)
        .env(INSIDE, folder)
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn works_through_another_gh() {
    let folder = temp_dir();
    let empty = json!({ "totalCount": 0, "nodes": [] });
    let counts = json!({ "checkRunCountsByState": [{ "count": 1, "state": "FAILURE" }], "statusContextCountsByState": [] });
    let summary = |head: &str| {
        let threads = json!({ "totalCount": 1, "nodes": [{ "isResolved": false }] });
        with(
            pull(head),
            json!({ "commits": rollup(counts.clone()), "reviewThreads": threads }),
        )
    };
    let page = json!({ "hasNextPage": false, "endCursor": null });
    let branch = json!({ "pullRequests": { "nodes": [summary("fork/r"), summary("o/r")], "pageInfo": page } });
    let checks = json!({ "totalCount": 2, "pageInfo": page, "nodes": [
        { "__typename": "CheckRun", "id": "check-1", "name": "build", "status": "COMPLETED", "conclusion": "FAILURE",
          "isRequired": true, "checkSuite": null },
        { "__typename": "StatusContext", "id": "status-1", "context": "preview", "state": "SUCCESS", "isRequired": false },
    ] });
    let comment = json!({
        "id": "comment-1", "author": { "login": "reviewer", "__typename": "User" }, "authorAssociation": "MEMBER",
        "url": "https://github.com/o/r/pull/7#r1", "body": "Please try this.",
        "createdAt": "2026-12-23T12:00:00Z", "updatedAt": "2026-12-23T12:00:00Z",
    });
    let threads = json!({ "totalCount": 101, "nodes": [{
        "id": "thread-1", "path": "index.ts", "line": 4, "isResolved": false, "isOutdated": false,
        "firstComment": { "nodes": [{ "diffHunk": "@@ -1 +1 @@" }] },
        "comments": { "totalCount": 1, "nodes": [comment] },
    }] });
    let detail = json!({
        "mergeCommitAllowed": true, "squashMergeAllowed": true, "rebaseMergeAllowed": false,
        "viewerDefaultMergeMethod": "SQUASH", "viewerPermission": "MAINTAIN",
        "pullRequest": with(pull("o/r"), json!({
            "body": "Description", "autoMergeRequest": null, "labels": empty, "reviewRequests": empty, "reviews": empty,
            "commits": rollup(checks), "reviewThreads": threads, "comments": empty,
        })),
    });
    for (name, data) in [
        (
            "detail",
            json!({ "viewer": { "login": "viewer" }, "repository": detail }),
        ),
        ("branch", json!({ "repository": branch })),
        (
            "merged",
            json!({ "mergePullRequest": { "pullRequest": { "id": "pull-7" } } }),
        ),
    ] {
        std::fs::write(folder.join(name), json!({ "data": data }).to_string()).unwrap();
    }
    let dir = folder.display();
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = auth ]; then case \"$*\" in *github.com*|*enterprise*) exit 1;; esac; exit 0; fi\n\
         body=$(cat); printf '%s\\n' \"$body\" >> '{dir}/bodies'\n\
         printf 'HTTP/2.0 200 OK\\r\\nContent-Type: application/json\\r\\n\\r\\n'\n\
         case \"$body\" in *mergePullRequest*) cat '{dir}/merged';; *BranchPulls*) cat '{dir}/branch';; *) cat '{dir}/detail';; esac\n"
    );
    let gh = folder.join("gh");
    std::fs::write(&gh, script).unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o700)).unwrap();
    inside(
        "answers",
        &folder,
        &format!("{dir}:{}", std::env::var("PATH").unwrap_or_default()),
    );
    // Flecten also looks where Homebrew puts it.
    if !["/opt/homebrew/bin/gh", "/usr/local/bin/gh"]
        .iter()
        .any(|file| Path::new(file).exists())
    {
        inside("without_gh", &folder, &format!("{dir}/missing"));
    }
}

fn folder() -> Option<PathBuf> {
    std::env::var_os(INSIDE).map(PathBuf::from)
}

#[tokio::test]
#[ignore = "run by works_through_another_gh with its own PATH"]
async fn without_gh() {
    let Some(folder) = folder() else { return };
    let signal = Abort::new();
    let found = access(Some("missing.example"), Some(&folder), true, &signal)
        .await
        .unwrap();
    assert_eq!(found, GitHubAccess::NoGh);
}

#[tokio::test]
#[ignore = "run by works_through_another_gh with its own PATH"]
async fn answers() {
    let Some(folder) = folder() else { return };
    let signal = Abort::new();
    let ask = async |host, remote| access(host, Some(&folder), remote, &signal).await.unwrap();
    assert_eq!(ask(None, false).await, GitHubAccess::NoRemote);
    assert_eq!(ask(None, true).await, GitHubAccess::OtherHost);
    assert_eq!(ask(Some("github.com"), true).await, GitHubAccess::SignedOut);
    assert_eq!(
        ask(Some("enterprise.example"), true).await,
        GitHubAccess::OtherHost
    );
    assert_eq!(ask(Some("github.example"), true).await, GitHubAccess::Ready);

    let bodies = || std::fs::read_to_string(folder.join("bodies")).unwrap_or_default();
    let repo = GitHubRepo {
        cwd: folder.clone(),
        host: "github.com".into(),
        repo: "o/r".into(),
        head_repo: None,
    };
    let wanted = OpenPullOptions {
        cwd: folder.clone(),
        repo: repo.clone(),
        head: "feature".into(),
        base: "main".into(),
        title: "Ignored".into(),
        body: String::new(),
        draft: false,
    };
    let existing = open_pull(wanted, &signal).await.unwrap();
    let shown = (
        existing.opened,
        existing.pull.number,
        existing.pull.title.as_str(),
    );
    assert_eq!(shown, (false, 7, "Update the app"));
    assert_eq!(bodies().lines().count(), 1);

    let detail = json!(read_pull_snapshot(&repo, 7, &signal).await.unwrap().detail);
    let summary =
        ["checks", "merge", "review", "unresolved"].map(|key| detail["pull"][key].clone());
    assert_eq!(json!(summary), json!(["failing", "clean", "required", 1]));
    let checks = detail["checks"].as_array().unwrap().iter();
    let checks: Vec<_> = checks
        .map(|check| json!([check["id"], check["state"], check["required"]]))
        .collect();
    assert_eq!(
        json!(checks),
        json!([["check-1", "failed", true], ["status-1", "passed", false]])
    );
    let thread = &detail["threads"][0];
    let shown = json!([
        thread["path"],
        thread["line"],
        thread["hunk"],
        thread["comments"][0]["author"]
    ]);
    assert_eq!(shown, json!(["index.ts", 4, "@@ -1 +1 @@", "reviewer"]));
    assert_eq!(
        (&detail["canWrite"], &detail["truncated"]),
        (&json!(true), &json!(true))
    );

    let operation = PullOperation::Merge {
        method: MergeMethod::Squash,
        head_sha: "1234567890".into(),
        auto: None,
    };
    act(
        &repo,
        &PullAct {
            session_id: None,
            number: 7,
            operation,
        },
        &signal,
    )
    .await
    .unwrap();
    let sent = bodies();
    let sent: Value = serde_json::from_str(
        sent.lines()
            .find(|body| body.contains("mergePullRequest"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(sent["variables"]["input"]["expectedHeadOid"], "1234567890");

    // Every check passed, but a workflow of the commit has not ended.
    let file = folder.join("detail");
    let mut answer: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let commit = &mut answer["data"]["repository"]["pullRequest"]["commits"]["nodes"][0]["commit"];
    let contexts = &mut commit["statusCheckRollup"]["contexts"];
    contexts["nodes"].as_array_mut().unwrap().remove(0);
    contexts["totalCount"] = json!(1);
    let run = json!({ "url": "https://github.com/o/r/actions/runs/1" });
    for (workflow, checks) in [(run, "pending"), (Value::Null, "passing")] {
        answer["data"]["repository"]["pullRequest"]["commits"]["nodes"][0]["commit"]["checkSuites"] =
            json!({ "nodes": [{ "status": "QUEUED", "workflowRun": workflow }] });
        std::fs::write(&file, answer.to_string()).unwrap();
        let detail = read_pull_snapshot(&repo, 7, &signal).await.unwrap().detail;
        assert_eq!(json!(detail.pull.checks), json!(checks));
    }
}
