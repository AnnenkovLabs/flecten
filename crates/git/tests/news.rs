use std::collections::HashMap;

use fl_git::github::{News, Seen, collect_news};
use fl_proto_services::git::{PullCheckState, PullChecks, PullComment, PullDetail};

fn detail(head: &str) -> PullDetail {
    serde_json::from_value(serde_json::json!({
        "pull": {
            "repo": "owner/repo", "number": 7, "title": "Update the app",
            "url": "https://github.com/owner/repo/pull/7", "author": "alex", "state": "open",
            "draft": false, "head": "feature", "headSha": head, "base": "main",
            "checks": "failing", "review": "none", "merge": "clean", "unresolved": 0,
            "insertions": 1, "deletions": 0, "updatedAt": "2026-12-23T12:00:00Z"
        },
        "body": "", "labels": [], "reviewers": [], "methods": ["squash"], "canWrite": true,
        "autoMerge": false,
        "checks": [{ "id": "check-1", "name": "build", "state": "failed", "required": true }],
        "threads": [], "reviews": [], "comments": [], "truncated": false
    }))
    .unwrap()
}

fn comment(author: &str) -> PullComment {
    PullComment {
        id: "comment-1".into(),
        author: author.into(),
        bot: false,
        body: "Please check this.\nThanks.".into(),
        url: "https://github.com/owner/repo/pull/7#issuecomment-1".into(),
        created_at: "2026-12-23T12:00:00Z".into(),
    }
}

fn news(before: Option<&Seen>, detail: &PullDetail, allowed: bool) -> News {
    let mut members = HashMap::new();
    if allowed {
        members.insert("comment-1".to_owned(), detail.pull.updated_at.clone());
    }
    collect_news(before, detail, "alex", &members, true)
}

fn texts(news: &News) -> Vec<&str> {
    news.entries
        .iter()
        .map(|entry| entry.text.as_str())
        .collect()
}

#[test]
fn tells_each_failure_once_per_head() {
    let first = news(None, &detail("123456789"), false);
    assert!(texts(&first).is_empty());
    assert_eq!(first.seen.failed, ["check-1"]);

    let mut quiet = detail("123456789");
    quiet.checks.clear();
    let before = news(None, &quiet, false).seen;
    let failed = news(Some(&before), &detail("123456789"), false);
    assert_eq!(texts(&failed), ["Check \"build\" failed on 1234567."]);
    assert!(texts(&news(Some(&failed.seen), &detail("123456789"), false)).is_empty());
    let next = news(Some(&failed.seen), &detail("abcdef012"), false);
    assert_eq!(texts(&next), ["Check \"build\" failed on abcdef0."]);
}

#[test]
fn reports_only_comments_of_others_who_may_be_heard() {
    let mut next = detail("123456789");
    let before = news(None, &next, false).seen;
    next.comments.push(comment("Alex"));
    assert!(texts(&news(Some(&before), &next, true)).is_empty());

    next.comments[0] = comment("outsider");
    assert!(texts(&news(Some(&before), &next, false)).is_empty());
    assert_eq!(
        texts(&news(Some(&before), &next, true)),
        ["outsider commented: \"Please check this. Thanks.\""]
    );
}

#[test]
fn checks_have_not_passed_while_a_workflow_runs() {
    let mut waiting = detail("123456789");
    waiting.checks[0].state = PullCheckState::Passed;
    waiting.pull.checks = PullChecks::Pending;
    let mut before = waiting.clone();
    before.checks.clear();
    let before = news(None, &before, false).seen;

    let still = news(Some(&before), &waiting, false);
    assert!(texts(&still).is_empty());
    waiting.pull.checks = PullChecks::Passing;
    let done = news(Some(&still.seen), &waiting, false);
    assert_eq!(texts(&done), ["All 1 checks passed on 1234567."]);
}
