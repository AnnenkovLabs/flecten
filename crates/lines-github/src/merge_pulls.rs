//! Merging one or several pull requests after one approval that lists them all.

use fl_base::{Error, Result, utf16};
use indexmap::IndexSet;
use serde::Deserialize;
use serde_json::json;

use crate::hub::Hub;
use crate::schemas::who;
use crate::writing::Writing;

const QUERY: &str = "query($owner: String!, $name: String!) {
  repository(owner: $owner, name: $name) {
    mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed viewerDefaultMergeMethod
  }
}";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    merge_commit_allowed: bool,
    squash_merge_allowed: bool,
    rebase_merge_allowed: bool,
    viewer_default_merge_method: String,
}

#[derive(Deserialize)]
struct Answer {
    repository: Settings,
}

pub(crate) struct Methods {
    pub allowed: Vec<&'static str>,
    /// The one used when nobody chooses.
    pub usual: &'static str,
}

impl Hub {
    pub(crate) async fn merge_methods(&self, repo: &str) -> Result<Methods> {
        let (owner, name) = repo.split_once('/').unwrap_or((repo, ""));
        let data = self
            .graphql(repo, QUERY, json!({ "owner": owner, "name": name }))
            .await?;
        let odd = || Error::invalid("Unexpected answer of GitHub about merging.");
        let found: Answer = fl_base::json::from_value(data).map_err(|_| odd())?;
        let s = found.repository;
        let allowed = [
            (s.merge_commit_allowed, "merge"),
            (s.squash_merge_allowed, "squash"),
            (s.rebase_merge_allowed, "rebase"),
        ];
        let usual = match s.viewer_default_merge_method.as_str() {
            "MERGE" => "merge",
            "SQUASH" => "squash",
            "REBASE" => "rebase",
            _ => return Err(odd()),
        };
        Ok(Methods {
            allowed: allowed.into_iter().filter(|a| a.0).map(|a| a.1).collect(),
            usual,
        })
    }
}

/// Each merge is bound to the commit named on the card, so a branch that moved in the meantime stays
/// unmerged.
pub(crate) async fn merge(
    w: &Writing<'_>,
    numbers: &[i64],
    wanted: Option<&str>,
) -> Result<String> {
    let repo = w.repo;
    let Methods { allowed, usual } = w.hub.merge_methods(repo).await?;
    let method = wanted.unwrap_or(usual);
    if !allowed.contains(&method) {
        let allowed = allowed.join(", ");
        return Err(Error::invalid(format!(
            "{repo} allows {allowed} merges, not {method}."
        )));
    }
    let mut pulls = Vec::new();
    for number in numbers.iter().copied().collect::<IndexSet<_>>() {
        let pull = w.pull(number).await?;
        let draft = pull.draft == Some(true);
        if pull.state != "open" || draft {
            let what = if draft { "a draft" } else { &pull.state };
            return Err(Error::invalid(format!(
                "#{number} is {what}; it cannot be merged."
            )));
        }
        pulls.push(pull);
    }
    let mut card = vec![format!("Merge into {repo} ({method}):")];
    card.extend(pulls.iter().map(|p| {
        format!(
            "- #{} {} ({}, {}) into {}",
            p.number,
            p.title,
            who(&p.user),
            utf16::head(&p.head.sha, 7),
            p.base.name
        )
    }));
    w.ask("merge", card.join("\n")).await?;
    let mut done = Vec::new();
    for pull in pulls {
        let body = json!({ "sha": pull.head.sha, "merge_method": method });
        let path = format!("/pulls/{}/merge", pull.number);
        done.push(match w.send("PUT", &path, Some(body)).await {
            Ok(()) => format!("Merged #{}.", pull.number),
            Err(error) => format!("Not merged #{}: {}", pull.number, error.message),
        });
    }
    Ok(done.join("\n"))
}
