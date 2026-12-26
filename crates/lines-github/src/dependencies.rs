//! Updates of dependency bots and new security alerts.

use std::sync::Arc;

use fl_base::{Result, time, utf16};
use indexmap::IndexMap;
use serde::Deserialize;

use crate::http::RATE_LIMITED;
use crate::hub::Hub;
use crate::schemas::{CheckRuns, Pull, login};
use crate::store::{Checks, Update};
use crate::wake::{Event, fence};

/// A burst of new updates is still arriving while the newest one is younger than this.
const BURST: i64 = 10 * 60_000;

pub(crate) fn is_dependency_bot(login: &str) -> bool {
    matches!(login, "dependabot[bot]" | "renovate[bot]")
}

#[derive(Deserialize)]
struct Advisory {
    severity: String,
    summary: String,
}

#[derive(Deserialize)]
struct Package {
    name: String,
}

#[derive(Deserialize)]
struct Dependency {
    package: Package,
}

#[derive(Deserialize)]
struct Alert {
    number: i64,
    html_url: String,
    security_advisory: Advisory,
    dependency: Dependency,
}

impl Hub {
    /// New critical and high alerts. The first poll is the baseline; no permission means no news.
    async fn new_alerts(&self, repo: &str) -> Result<Vec<Alert>> {
        let path = format!(
            "/repos/{repo}/dependabot/alerts?state=open&severity=critical,high&per_page=100"
        );
        let mut open = match self.feed::<Vec<Alert>>(repo, "alerts", &path).await {
            Ok(Some(feed)) => feed,
            Err(error) if error.code == RATE_LIMITED => return Err(error),
            _ => return Ok(Vec::new()),
        };
        let rows = std::mem::take(&mut open.rows);
        self.keep(open);
        let numbers = rows.iter().map(|a| a.number).collect();
        let before = self
            .app
            .store
            .data()
            .alerts
            .insert(repo.to_owned(), numbers);
        Ok(match before {
            Some(before) => rows
                .into_iter()
                .filter(|a| !before.contains(&a.number))
                .collect(),
            None => Vec::new(),
        })
    }

    /// Dependency bots never wake a line one pull request at a time: failed checks are gathered
    /// until every update has finished its checks, and arrive in one wake together with new security
    /// alerts. Each failing update is named once until its checks pass again.
    /// shortcut: a job that stays queued holds the others back; the daily watch still sees them.
    pub(crate) async fn dependencies(self: &Arc<Self>, repo: &str, pulls: &[Pull]) -> Result<()> {
        let Some(owner) = self.owner(repo) else {
            return Ok(());
        };
        let bots: Vec<&Pull> = pulls
            .iter()
            .filter(|p| is_dependency_bot(login(&p.user)))
            .collect();
        let slug = self.app.slug();
        let before = self
            .app
            .store
            .data()
            .updates
            .get(repo)
            .cloned()
            .unwrap_or_default();
        let mut state = IndexMap::new();
        for pull in &bots {
            let id = pull.number.to_string();
            let known = before.get(&id);
            let name = format!("checks:{}", pull.number);
            let path = format!(
                "/repos/{repo}/commits/{}/check-runs?per_page=100",
                pull.head.sha
            );
            let mut status = known
                .filter(|k| k.sha == pull.head.sha)
                .map_or(Checks::Pending, |k| k.status);
            if let Some(feed) = self.feed::<CheckRuns>(repo, &name, &path).await? {
                let theirs = || {
                    let runs = feed.rows.check_runs.iter();
                    runs.filter(|r| r.slug() != slug.as_deref())
                };
                status = if theirs().any(|r| r.status != "completed") {
                    Checks::Pending
                } else if theirs()
                    .any(|r| matches!(r.conclusion.as_deref(), Some("failure" | "timed_out")))
                {
                    Checks::Failed
                } else {
                    Checks::Passed
                };
                self.keep(feed);
            }
            let update = Update {
                sha: pull.head.sha.clone(),
                status,
                told: status != Checks::Passed && known.is_some_and(|k| k.told),
            };
            state.insert(id, update);
        }
        let young = |p: &&Pull| {
            let created = p.created_at.as_deref().and_then(time::parse_iso);
            created.is_some_and(|at| time::now_ms() - at < BURST)
        };
        let settled =
            !state.values().any(|s| s.status == Checks::Pending) && !bots.iter().any(young);
        let failed: Vec<&Pull> = bots
            .iter()
            .copied()
            .filter(|p| {
                let item = state.get(&p.number.to_string());
                settled && item.is_some_and(|s| s.status == Checks::Failed && !s.told)
            })
            .collect();
        self.app.store.data().updates.insert(repo.to_owned(), state);
        let found = self.new_alerts(repo).await?;
        if failed.is_empty() && found.is_empty() {
            return Ok(());
        }
        let numbers: Vec<_> = found.iter().map(|a| a.number.to_string()).collect();
        let heads: Vec<_> = failed
            .iter()
            .map(|p| format!("{}@{}", p.number, utf16::head(&p.head.sha, 7)))
            .collect();
        let key = format!(
            "github:dependencies:{repo}:{}:{}",
            numbers.join(","),
            heads.join(",")
        );
        let Some(claim) = self.claim(&key) else {
            return Ok(());
        };
        let mut sections = vec![format!("## Dependency news in {repo}")];
        if !found.is_empty() {
            let rows: Vec<_> = found
                .iter()
                .map(|a| {
                    format!(
                        "- Alert {} ({}) in {}: {} {}",
                        a.number,
                        a.security_advisory.severity,
                        a.dependency.package.name,
                        a.security_advisory.summary,
                        a.html_url
                    )
                })
                .collect();
            sections.push("### New security alerts".to_owned());
            sections.push(fence(&rows.join("\n")));
        }
        if !failed.is_empty() {
            let rows: Vec<_> = failed
                .iter()
                .map(|p| format!("- #{} {} {}", p.number, p.title, p.html_url))
                .collect();
            sections.push("### Updates whose checks fail".to_owned());
            sections.push(fence(&rows.join("\n")));
        }
        let number = failed.first().map_or(0, |p| p.number);
        let from = format!("Dependency updates on {repo}");
        let reason = match found.is_empty() {
            false => "security alert",
            true => "dependency update failed",
        };
        let body = sections.join("\n\n");
        let event = Event::new(repo, number, from, key, body, reason);
        let done = self.wake(&owner.line, event).await;
        if done.is_ok()
            && let Some(state) = self.app.store.data().updates.get_mut(repo)
        {
            for pull in &failed {
                if let Some(item) = state.get_mut(&pull.number.to_string()) {
                    item.told = true;
                }
            }
        }
        claim.settle(&done);
        done
    }
}
