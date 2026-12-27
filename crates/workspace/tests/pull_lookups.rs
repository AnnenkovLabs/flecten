//! When GitHub is asked about the pull request of a branch. The checks run in a child of the test
//! binary whose `gh` is a script.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::testing::temp_dir;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::context_reference::ContextReference;
use fl_events::{Event, Message, RoutedCommand};
use fl_git::git::OpenPullInput;
use fl_ports::{
    CommandReply, EventListener, HistoryHold, JournalReplay, PoolUpdate, RecoveryWatch,
    SessionActivity, SessionPool, SessionUpdate, StampedListener, Subscription, TextGenerator,
};
use fl_proto::summary_interaction::SummaryInteraction;
use fl_proto_services::git::{GitAction, GitRun, Pull};
use fl_workspace::{GitService, GitServiceOptions, PullService, git_runtime};
use serde_json::{Value, json};

use crate::files::git;

const INSIDE: &str = "FL_WORKSPACE_LOOKUPS";

/// A pool without chats that passes events on.
#[derive(Default)]
struct Pool(Mutex<Vec<EventListener>>);

#[rustfmt::skip]
impl SessionPool for Pool {
    fn send(&self, _: RoutedCommand) -> BoxFuture<'static, Result<CommandReply>> {
        Box::pin(std::future::ready(Ok(CommandReply::Json(json!({})))))
    }
    fn subscribe(&self, listener: EventListener) -> Subscription {
        self.0.lock().unwrap().push(listener);
        Subscription::none()
    }
    fn publish(&self, event: Event) {
        assert_ne!(event.name(), "error", "{event:?}");
        self.0.lock().unwrap().iter().for_each(|listener| listener(&event));
    }
    fn activity(&self) -> Vec<SessionActivity> { Vec::new() }
    fn is_busy(&self) -> bool { false }
    fn busy(&self, _: &str) -> bool { false }
    fn running(&self, _: &str) -> bool { false }
    fn focused(&self) -> Option<String> { None }
    fn subscribe_stamped(&self, _: StampedListener) -> Subscription { unreachable!() }
    fn replay(&self, _: &str) -> JournalReplay { unreachable!() }
    fn waits_for(&self, _: &str) -> bool { unreachable!() }
    fn history(&self) -> Vec<Message> { unreachable!() }
    fn update(&self, _: PoolUpdate) { unreachable!() }
    fn update_session(&self, _: &str, _: SessionUpdate) { unreachable!() }
    fn flush(&self, _: Option<String>) -> BoxFuture<'static, Result<()>> { unreachable!() }
    fn close(&self, _: String) -> BoxFuture<'static, Result<()>> { unreachable!() }
    fn hold_history(&self, _: String) -> BoxFuture<'static, Result<Box<dyn HistoryHold>>> { unreachable!() }
    fn begin_recovery(&self) -> Box<dyn RecoveryWatch> { unreachable!() }
    fn resume(&self, _: String, _: String, _: Arc<dyn Fn() -> bool + Send + Sync>) -> BoxFuture<'static, Result<bool>> { unreachable!() }
    fn receive_summary_interaction(&self, _: &str, _: &str, _: SummaryInteraction) { unreachable!() }
    fn take_summary_context(&self, _: &str) -> Option<ContextReference> { unreachable!() }
    fn dispose(&self) -> BoxFuture<'static, ()> { unreachable!() }
}

struct Silent;

impl TextGenerator for Silent {
    fn generate(
        &self,
        _: &str,
        _: &str,
        _: Option<&str>,
        _: Abort,
    ) -> BoxFuture<'static, Result<String>> {
        Box::pin(async { Err(Error::internal("No model.")) })
    }
}

#[test]
fn github_is_asked_only_when_something_may_have_changed() {
    let folder = temp_dir();
    let fields = json!({
        "id": "pull-7", "number": 7, "title": "Update", "url": "https://github.com/owner/repo/pull/7",
        "state": "OPEN", "isDraft": false, "headRefName": "feature", "headRefOid": "1234567890",
        "baseRefName": "main", "author": { "login": "author" }, "reviewDecision": null,
        "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN", "additions": 4, "deletions": 2,
        "updatedAt": "2026-12-23T12:00:00Z", "repository": { "nameWithOwner": "owner/repo" },
        "headRepository": { "nameWithOwner": "owner/repo" }, "commits": { "nodes": [] },
        "reviewThreads": { "totalCount": 0, "nodes": [] },
    });
    let page = json!({ "hasNextPage": false, "endCursor": null });
    let branch = json!({ "data": { "repository": { "pullRequests": { "nodes": [fields], "pageInfo": page } } } });
    std::fs::write(folder.join("branch"), branch.to_string()).unwrap();
    let dir = folder.display();
    let script = format!(
        "#!/bin/sh\n[ \"$1\" = auth ] && exit 0\ncat | grep -o BranchPulls | head -n 1 >> '{dir}/lookups'\n\
         printf 'HTTP/2.0 200 OK\\r\\nContent-Type: application/json\\r\\n\\r\\n'\ncat '{dir}/branch'\n"
    );
    std::fs::write(folder.join("gh"), script).unwrap();
    std::fs::set_permissions(folder.join("gh"), std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = std::env::var("PATH").unwrap_or_default();
    let status = Process::new(std::env::current_exe().unwrap())
        .args([
            "pull_lookups::inside_",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("PATH", format!("{dir}:{path}"))
        .env(INSIDE, &*folder)
        .status()
        .unwrap();
    assert!(status.success());
}

struct Project {
    root: PathBuf,
    cwd: PathBuf,
    pool: Arc<Pool>,
    git: GitService,
    pulls: PullService,
}

/// A checkout of a branch whose pushes go to a folder: nothing leaves the machine.
fn project(name: &str) -> Option<Project> {
    let root = std::env::var_os(INSIDE).map(PathBuf::from)?;
    let cwd = root.join(name);
    let bare = root.join(format!("{name}.git"));
    std::fs::create_dir(&cwd).unwrap();
    let _ = std::fs::remove_file(root.join("lookups"));
    let run = |args: &[&str]| git(&cwd, args);
    run(&["init", "-q", "-b", "feature"]);
    for (key, value) in [
        ("user.name", "T"),
        ("user.email", "t@example.com"),
        ("commit.gpgsign", "false"),
    ] {
        run(&["config", key, value]);
    }
    run(&["commit", "-q", "--allow-empty", "-m", "Initial"]);
    run(&["init", "-q", "--bare", bare.to_str().unwrap()]);
    run(&[
        "remote",
        "add",
        "origin",
        "https://github.com/owner/repo.git",
    ]);
    run(&[
        "remote",
        "set-url",
        "--push",
        "origin",
        bare.to_str().unwrap(),
    ]);
    run(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ]);
    let pool = Arc::new(Pool::default());
    let (git, pulls) = git_runtime(GitServiceOptions {
        project: cwd.clone(),
        pool: pool.clone(),
        trusted: Arc::new(|| true),
        sandbox_root: Arc::new(|| None),
        generate: Arc::new(Silent),
    });
    Some(Project {
        root,
        cwd,
        pool,
        git,
        pulls,
    })
}

fn lookups(root: &Path) -> usize {
    std::fs::read_to_string(root.join("lookups")).map_or(0, |text| text.lines().count())
}

#[tokio::test]
#[ignore = "run by github_is_asked_only_when_something_may_have_changed with its own PATH"]
async fn inside_one_question_per_head() {
    let Some(Project {
        root,
        cwd,
        git: service,
        pulls,
        ..
    }) = project("heads")
    else {
        return;
    };
    let number = async || {
        service
            .status(None, false)
            .await
            .unwrap()
            .pull
            .map(|pull| pull.number)
    };
    let both = tokio::join!(number(), number());
    assert_eq!(both, (Some(7), Some(7)));
    assert_eq!((number().await, lookups(&root)), (Some(7), 1));
    git(&cwd, &["commit", "-q", "--allow-empty", "-m", "Next"]);
    assert_eq!((number().await, lookups(&root)), (Some(7), 2));
    let push = GitRun::Run {
        action_id: "push".into(),
        session_id: None,
        action: GitAction::Push,
        expected_branch: Some("feature".into()),
        message: None,
        paths: None,
        new_branch: None,
        draft: None,
    };
    assert!(service.run(push).await.unwrap().pushed);
    assert_eq!(lookups(&root), 3);
    assert_eq!((number().await, lookups(&root)), (Some(7), 3));
    // The default branch has no pull request, so nobody is asked.
    git(
        &cwd,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/feature",
        ],
    );
    git(&cwd, &["commit", "-q", "--allow-empty", "-m", "Default"]);
    assert_eq!((number().await, lookups(&root)), (None, 3));
    pulls.dispose().await;
}

#[tokio::test]
#[ignore = "run by github_is_asked_only_when_something_may_have_changed with its own PATH"]
async fn inside_an_unlinked_one_is_not_found_again() {
    let Some(Project {
        root,
        pool,
        pulls,
        git: _git,
        ..
    }) = project("links")
    else {
        return;
    };
    let pull: Pull = serde_json::from_value(json!({
        "repo": "owner/repo", "number": 7, "title": "Update", "url": "https://github.com/owner/repo/pull/7",
        "author": "author", "state": "open", "draft": false, "head": "feature", "headSha": "1234567890", "base": "main",
        "checks": "none", "review": "none", "merge": "clean", "unresolved": 0, "insertions": 4, "deletions": 2,
        "updatedAt": "2026-12-23T12:00:00Z",
    }))
    .unwrap();
    pulls.link("s_chat", pull).await.unwrap();
    pulls.unlink("s_chat".into(), 7).await.unwrap();
    assert!(!pulls.links().await.unwrap().contains_key("s_chat"));
    let say = |value: Value| pool.publish(serde_json::from_value(value).unwrap());
    for (asked, session) in [(1, "s_chat"), (2, "s_other")] {
        let call = json!({ "id": "call", "name": "bash", "args": {} });
        say(json!({ "type": "tool.started", "sessionId": session, "call": call }));
        let usage = json!({ "input": 0, "output": 0, "cached": 0 });
        let result = json!({ "sessionId": session, "pass": true, "stopReason": "done", "summary": "", "turns": 1, "usage": usage });
        say(json!({ "type": "session.finished", "sessionId": session, "result": result }));
        for _ in 0..500 {
            if lookups(&root) >= asked {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    let mut found = pulls.links().await.unwrap();
    for _ in 0..500 {
        if found.contains_key("s_other") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
        found = pulls.links().await.unwrap();
    }
    assert_eq!(found["s_other"][0].pull.number, 7);
    assert!(!found.contains_key("s_chat"));
    pulls.dispose().await;
}

#[tokio::test]
async fn a_failed_background_fetch_waits_for_the_person() {
    let root = temp_dir();
    let (cwd, bare) = (root.join("project"), root.join("remote.git"));
    std::fs::create_dir(&cwd).unwrap();
    let run = |args: &[&str]| git(&cwd, args);
    run(&["init", "-q", "-b", "feature"]);
    for (key, value) in [("user.name", "T"), ("user.email", "t@example.com")] {
        run(&["config", key, value]);
    }
    run(&["config", "commit.gpgsign", "false"]);
    run(&["commit", "-q", "--allow-empty", "-m", "Initial"]);
    run(&["remote", "add", "origin", bare.to_str().unwrap()]);
    let (service, pulls) = git_runtime(GitServiceOptions {
        project: cwd.clone(),
        pool: Arc::new(Pool::default()),
        trusted: Arc::new(|| true),
        sandbox_root: Arc::new(|| None),
        generate: Arc::new(Silent),
    });
    // The remote is not there yet, so this fetch fails.
    service.status(None, true).await.unwrap();
    run(&["clone", "-q", "--bare", ".", bare.to_str().unwrap()]);
    git(&bare, &["branch", "other", "feature"]);
    let fetched = || cwd.join(".git/refs/remotes/origin/other").exists();

    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(46)).await;
    tokio::time::resume();
    service.status(None, true).await.unwrap();
    assert!(!fetched());

    let push = GitRun::Run {
        action_id: "push".into(),
        session_id: None,
        action: GitAction::Push,
        expected_branch: Some("feature".into()),
        message: None,
        paths: None,
        new_branch: None,
        draft: None,
    };
    assert!(service.run(push).await.unwrap().pushed);
    service.status(None, true).await.unwrap();
    assert!(fetched());
    pulls.dispose().await;
    service.dispose().await;
}

#[tokio::test]
#[ignore = "run by github_is_asked_only_when_something_may_have_changed with its own PATH"]
async fn inside_a_fork_sends_its_pull_requests_to_the_parent() {
    let Some(Project {
        root,
        cwd,
        git: service,
        pulls,
        ..
    }) = project("fork")
    else {
        return;
    };
    let script = std::fs::read_to_string(root.join("gh")).unwrap();
    let empty = json!({ "data": { "repository": { "pullRequests": {
        "nodes": [], "pageInfo": { "hasNextPage": false, "endCursor": null } } } } });
    let parent = json!({ "data": { "repository": {
        "id": "R_1", "parent": { "nameWithOwner": "base/repo" } } } });
    std::fs::write(root.join("empty"), empty.to_string()).unwrap();
    std::fs::write(root.join("parent"), parent.to_string()).unwrap();
    let dir = root.display();
    std::fs::write(
        root.join("gh"),
        format!(
            "#!/bin/sh\n[ \"$1\" = auth ] && exit 0\nbody=$(cat)\n\
             printf '%s\\n' \"$body\" >> '{dir}/bodies'\n\
             printf 'HTTP/2.0 200 OK\\r\\nContent-Type: application/json\\r\\n\\r\\n'\n\
             case \"$body\" in *BranchPulls*) cat '{dir}/empty';; *) cat '{dir}/parent';; esac\n"
        ),
    )
    .unwrap();
    // The pull request cannot be read back here; what was sent is what counts.
    let opened = pulls
        .open(OpenPullInput {
            cwd: cwd.clone(),
            base: "main".into(),
            title: "Add".into(),
            body: String::new(),
            draft: false,
        })
        .await;
    assert!(opened.is_err());
    let sent = std::fs::read_to_string(root.join("bodies")).unwrap();
    let asked: Vec<Value> = sent
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let branches: Vec<_> = asked
        .iter()
        .filter(|body| body["query"].as_str().unwrap().contains("BranchPulls"))
        .map(|body| body["variables"]["owner"].as_str().unwrap())
        .collect();
    // The fork's own pull request first, then those of the parent.
    assert_eq!(branches, ["owner", "base"]);
    let input = asked
        .iter()
        .find_map(|body| body["variables"].get("input"))
        .unwrap();
    assert_eq!(input["headRefName"], "owner:feature");
    drop(service);
    pulls.dispose().await;
    std::fs::write(root.join("gh"), script).unwrap();
}
