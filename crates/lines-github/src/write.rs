//! The changes of the `github` tool that go through `Writing`.

use fl_base::{Error, Result, utf16};
use serde_json::{Map, Value, json};

use crate::args::{Args, Operation, Verdict, need};
use crate::http::Call;
use crate::merge_pulls::merge;
use crate::reports::Release;
use crate::schemas::{Created, who};
use crate::writing::Writing;

fn put(body: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        body.insert(key.to_owned(), value);
    }
}

fn filled(value: Option<&str>) -> Option<Value> {
    value.filter(|text| !text.is_empty()).map(Value::from)
}

async fn review(w: &Writing<'_>, a: &Args) -> Result<String> {
    let number = need(a.number, "number")?;
    let verdict = a.verdict.ok_or_else(|| Error::invalid("Give verdict."))?;
    let pull = w.pull(number).await?;
    let author = who(&pull.user);
    let theirs = w.hub.app.person().as_deref() != Some(author);
    let body = a.body.as_deref().filter(|text| !text.is_empty());
    // A later push does not inherit the review; unread, the head of now stands.
    let read = w.hub.seen_head(w.ctx.owner_session(), w.repo, number);
    let head = read.unwrap_or_else(|| pull.head.sha.clone());
    if verdict == Verdict::Approve && theirs {
        let target = format!(
            "Approve {}#{number} \"{}\" by {author} at {}. {}",
            w.repo,
            pull.title,
            utf16::head(&head, 7),
            body.unwrap_or_default()
        );
        w.ask("approve", target).await?;
    } else {
        let said = body.unwrap_or(verdict.name());
        let target = format!("Post a review on {}#{number}: {said}", w.repo);
        w.unless("review", target, Some(number)).await?;
    }
    let comments: Vec<Value> = a
        .comments
        .iter()
        .flatten()
        .map(|c| {
            let mut row = Map::new();
            put(&mut row, "path", Some(c.path.clone().into()));
            put(&mut row, "line", Some(c.line.into()));
            put(&mut row, "side", Some("RIGHT".into()));
            if let Some(start) = c.start_line.filter(|line| *line > 0) {
                put(&mut row, "start_line", Some(start.into()));
                put(&mut row, "start_side", Some("RIGHT".into()));
            }
            put(&mut row, "body", Some(c.body.clone().into()));
            Value::Object(row)
        })
        .collect();
    let mut sent = Map::new();
    put(&mut sent, "event", Some(verdict.event().into()));
    put(&mut sent, "commit_id", Some(head.into()));
    put(&mut sent, "body", body.map(Value::from));
    put(&mut sent, "comments", Some(comments.into()));
    let path = format!("/pulls/{number}/reviews");
    w.send("POST", &path, Some(sent.into())).await?;
    Ok("Posted the review.".to_owned())
}

async fn find_release(w: &Writing<'_>, tag: &str) -> Result<Option<Release>> {
    let path = format!("/repos/{}/releases?per_page=100", w.repo);
    let list: Vec<Release> = w.hub.list(w.repo, &path).await?;
    Ok(list.into_iter().find(|r| r.tag_name == tag))
}

async fn release_draft(w: &Writing<'_>, a: &Args) -> Result<String> {
    let tag = need(a.tag.as_deref(), "tag")?;
    let found = find_release(w, tag).await?;
    if found.as_ref().is_some_and(|r| !r.draft) {
        return Err(Error::invalid(format!(
            "{tag} is published already. A published tag never moves; use a new version."
        )));
    }
    let target = format!("Draft the release {tag} of {}", w.repo);
    w.unless("release_draft", target, None).await?;
    let branch = a
        .reference
        .clone()
        .unwrap_or_else(|| w.hub.default_branch(w.repo));
    let mut body = Map::new();
    put(&mut body, "tag_name", Some(tag.into()));
    put(&mut body, "target_commitish", Some(branch.into()));
    put(
        &mut body,
        "name",
        Some(a.title.as_deref().unwrap_or(tag).into()),
    );
    put(&mut body, "draft", Some(true.into()));
    match filled(a.body.as_deref()) {
        Some(text) => put(&mut body, "body", Some(text)),
        None if found.is_none() => put(&mut body, "generate_release_notes", Some(true.into())),
        None => {}
    }
    let (method, path) = match &found {
        Some(release) => ("PATCH", format!("/releases/{}", release.id)),
        None => ("POST", "/releases".to_owned()),
    };
    w.send(method, &path, Some(body.into())).await?;
    let draft = find_release(w, tag).await?;
    let verb = if found.is_some() {
        "Updated"
    } else {
        "Created"
    };
    let url = draft.map_or_else(String::new, |r| r.html_url);
    Ok(format!("{verb} the draft release {tag}. {url}"))
}

async fn issue_create(w: &Writing<'_>, a: &Args) -> Result<String> {
    let title = need(a.title.as_deref(), "title")?;
    let target = format!("Open an issue in {}: {title}", w.repo);
    w.unless("issue_create", target, None).await?;
    let call = Call {
        body: Some(json!({
            "title": title,
            "body": a.body.as_deref().unwrap_or_default(),
            "labels": a.labels.clone().unwrap_or_default(),
            "assignees": a.assignees.clone().unwrap_or_default(),
        })),
        signal: Some(&w.ctx.signal),
        ..Call::default()
    };
    let path = format!("/repos/{}/issues", w.repo);
    let made: Created = w
        .hub
        .request("POST", w.repo, &path, call)
        .await?
        .json()?
        .ok_or_else(|| Error::invalid("GitHub did not open the issue."))?;
    let number = made.number.unwrap_or_default();
    Ok(format!("Opened {}#{number}. {}", w.repo, made.html_url))
}

async fn dismiss(w: &Writing<'_>, a: &Args) -> Result<String> {
    let kind = a.kind.ok_or_else(|| Error::invalid("Give kind."))?;
    let n = need(a.number, "number")?;
    let reason = need(a.reason.as_deref(), "reason")?;
    if !kind.reasons().contains(&reason) {
        let list = kind.reasons().join(", ");
        return Err(Error::invalid(format!(
            "A {} alert is dismissed as one of: {list}.",
            kind.name()
        )));
    }
    let comment = a.body.as_deref().map(|body| utf16::head(body, 280));
    let target = format!(
        "Dismiss {} alert {n} of {} as \"{reason}\". {}",
        kind.name(),
        w.repo,
        comment.unwrap_or_default()
    );
    w.ask("dismiss_alert", target).await?;
    let secret = kind == crate::alerts::AlertKind::SecretScanning;
    let mut body = Map::new();
    let (state, why, note) = match secret {
        true => ("resolved", "resolution", "resolution_comment"),
        false => ("dismissed", "dismissed_reason", "dismissed_comment"),
    };
    put(&mut body, "state", Some(state.into()));
    put(&mut body, why, Some(reason.into()));
    put(&mut body, note, filled(comment));
    let path = format!("/{}/{n}", kind.path());
    w.send("PATCH", &path, Some(body.into())).await?;
    Ok("Dismissed the alert.".to_owned())
}

pub(crate) async fn write(w: &Writing<'_>, a: &Args) -> Result<String> {
    let repo = w.repo;
    let number = || need(a.number, "number");
    Ok(match a.operation {
        Operation::Review => review(w, a).await?,
        Operation::Rerun => {
            let run = need(a.run, "run")?;
            let target = format!("Run the failed jobs of run {run} in {repo} again");
            w.unless("rerun", target, None).await?;
            let path = format!("/actions/runs/{run}/rerun-failed-jobs");
            w.send("POST", &path, None).await?;
            "The failed jobs are running again.".to_owned()
        }
        Operation::Ready => {
            let n = number()?;
            let pull = w.pull(n).await?;
            let target = format!("Mark {repo}#{n} \"{}\" ready for review", pull.title);
            w.unless("ready", target, Some(n)).await?;
            let id = need(pull.node_id.as_deref(), "a pull request GitHub knows")?;
            let query = "mutation($id: ID!) { markPullRequestReadyForReview(input: { pullRequestId: $id }) { clientMutationId } }";
            w.hub.graphql(repo, query, json!({ "id": id })).await?;
            "Marked it ready for review.".to_owned()
        }
        Operation::UpdateBranch => {
            let n = number()?;
            let pull = w.pull(n).await?;
            let target = format!("Merge {} into the branch of {repo}#{n}", pull.base.name);
            w.unless("update_branch", target, Some(n)).await?;
            let body = json!({ "expected_head_sha": pull.head.sha });
            let path = format!("/pulls/{n}/update-branch");
            w.send("PUT", &path, Some(body)).await?;
            "GitHub is merging the base branch into it.".to_owned()
        }
        Operation::RequestReviewers => {
            let n = number()?;
            let reviewers = a.reviewers.clone().unwrap_or_default();
            let teams = a.teams.clone().unwrap_or_default();
            if reviewers.is_empty() && teams.is_empty() {
                return Err(Error::invalid("Give reviewers or teams."));
            }
            let names = [&reviewers[..], &teams[..]].concat().join(", ");
            let target = format!("Ask {names} to review {repo}#{n}");
            w.unless("request_reviewers", target, Some(n)).await?;
            let body = json!({ "reviewers": reviewers, "team_reviewers": teams });
            let path = format!("/pulls/{n}/requested_reviewers");
            w.send("POST", &path, Some(body)).await?;
            format!("Asked {names} for a review.")
        }
        Operation::Close | Operation::Reopen => {
            let n = number()?;
            let closing = a.operation == Operation::Close;
            let reason = match closing {
                false => "reopened",
                true => a.reason.as_deref().unwrap_or("completed"),
            };
            if closing && !["completed", "not_planned", "duplicate"].contains(&reason) {
                return Err(Error::invalid(
                    "Close with reason completed, not_planned or duplicate.",
                ));
            }
            let (word, op) = match closing {
                true => ("Close", "close"),
                false => ("Reopen", "reopen"),
            };
            let target = format!("{word} {repo}#{n} ({reason})");
            w.unless(op, target, Some(n)).await?;
            let state = if closing { "closed" } else { "open" };
            let body = json!({ "state": state, "state_reason": reason });
            w.send("PATCH", &format!("/issues/{n}"), Some(body)).await?;
            if closing { "Closed." } else { "Reopened." }.to_owned()
        }
        Operation::IssueCreate => issue_create(w, a).await?,
        Operation::IssueEdit => {
            let n = number()?;
            let what = a.title.as_deref().or(a.body.as_deref()).unwrap_or_default();
            let target = format!("Edit {repo}#{n}: {what}");
            w.unless("issue_edit", target, Some(n)).await?;
            let mut body = Map::new();
            put(&mut body, "title", filled(a.title.as_deref()));
            put(&mut body, "body", a.body.clone().map(Value::from));
            put(&mut body, "assignees", a.assignees.clone().map(Value::from));
            w.send("PATCH", &format!("/issues/{n}"), Some(body.into()))
                .await?;
            "Edited it.".to_owned()
        }
        Operation::ReleaseDraft => release_draft(w, a).await?,
        Operation::ReleasePublish => {
            let tag = need(a.tag.as_deref(), "tag")?;
            let found = find_release(w, tag).await?.filter(|r| r.draft);
            let found =
                found.ok_or_else(|| Error::invalid(format!("There is no draft release {tag}.")))?;
            let target = format!(
                "Publish the release {tag} \"{}\" of {repo} {}",
                found.name.as_deref().unwrap_or_default(),
                found.html_url
            );
            w.ask("release_publish", target).await?;
            let path = format!("/releases/{}", found.id);
            w.send("PATCH", &path, Some(json!({ "draft": false })))
                .await?;
            format!("Published {tag}.")
        }
        Operation::DismissAlert => dismiss(w, a).await?,
        Operation::Merge => {
            let numbers = match &a.numbers {
                Some(numbers) => numbers.clone(),
                None => vec![number()?],
            };
            merge(w, &numbers, a.method.as_deref()).await?
        }
        _ => return Err(Error::invalid("Unknown operation.")),
    })
}
