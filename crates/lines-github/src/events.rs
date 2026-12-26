//! Comments, new issues and pull requests, and the `flecten` label.

use std::sync::Arc;

use fl_base::Result;
use fl_lines::GithubPrompt;
use indexmap::IndexMap;

use crate::dependencies::is_dependency_bot;
use crate::hub::Hub;
use crate::lock;
use crate::schemas::{Comment, Commit, Issue, Pull, PullFile, User, login};
use crate::wake::{Event, fence, skip};

/// The label that hands an issue to a line.
pub(crate) const LABEL: &str = "flecten";

/// A new issue or pull request.
pub(crate) struct Item<'a> {
    pub number: i64,
    pub title: &'a str,
    pub body: &'a str,
    pub html_url: &'a str,
    pub user: &'a Option<User>,
}

impl<'a> From<&'a Issue> for Item<'a> {
    fn from(i: &'a Issue) -> Self {
        Self {
            number: i.number,
            title: &i.title,
            body: &i.body,
            html_url: &i.html_url,
            user: &i.user,
        }
    }
}

impl<'a> From<&'a Pull> for Item<'a> {
    fn from(p: &'a Pull) -> Self {
        Self {
            number: p.number,
            title: &p.title,
            body: &p.body,
            html_url: &p.html_url,
            user: &p.user,
        }
    }
}

impl Hub {
    /// A comment that may mention the bot.
    pub(crate) async fn comment(
        self: &Arc<Self>,
        repo: &str,
        number: i64,
        c: &Comment,
    ) -> Result<()> {
        let (Some(slug), Some(bot)) = (self.app.slug(), self.app.bot_login()) else {
            return Ok(());
        };
        let author = login(&c.user);
        if author.is_empty() || author == bot || !crate::mentions(&c.body, &slug) {
            return Ok(());
        }
        let Some(owner) = self.owner(repo) else {
            return Ok(());
        };
        let key = format!("github:comment:{}", c.id);
        let Some(claim) = self.claim(&key) else {
            return Ok(());
        };
        let done = async {
            let from = format!("{author} on {repo}#{number}");
            let Some(level) = self.trust(repo, author).await? else {
                return skip(&owner.line, &from, &key, "No write access").await;
            };
            let context = self.describe(repo, number, author).await?;
            let title = context
                .split('\n')
                .nth(1)
                .and_then(|row| row.get("- Title: ".len()..))
                .unwrap_or(&from)
                .to_owned();
            let body = format!("{context}\n\n### Comment by {author}\n{}", fence(&c.body));
            let mut event = Event::new(repo, number, from, key.clone(), body, "mention");
            event.trust = level;
            event.person = self.app.person().as_deref() == Some(author);
            event.reply = true;
            event.thread = Some((c.html_url.clone(), c.body.clone(), title));
            self.wake(&owner.line, event).await
        }
        .await;
        claim.settle(&done);
        done
    }

    /// A new issue or pull request: a mention in its body, triage, or a pull request without a
    /// description.
    pub(crate) async fn opened(
        self: &Arc<Self>,
        repo: &str,
        item: Item<'_>,
        pull: Option<&Pull>,
    ) -> Result<()> {
        let (Some(slug), Some(bot), Some(owner)) =
            (self.app.slug(), self.app.bot_login(), self.owner(repo))
        else {
            return Ok(());
        };
        let author = login(item.user);
        if author.is_empty() || author == bot {
            return Ok(());
        }
        let number = item.number;
        let from = format!("{author} on {repo}#{number}");
        let person = self.app.person();
        let own = person.as_deref() == Some(author);
        if crate::mentions(item.body, &slug) {
            let key = format!("github:opened:{repo}#{number}");
            let Some(claim) = self.claim(&key) else {
                return Ok(());
            };
            let done = async {
                let Some(level) = self.trust(repo, author).await? else {
                    return skip(&owner.line, &from, &key, "No write access").await;
                };
                let context = self.describe(repo, number, author).await?;
                let body = format!(
                    "{context}\n\n### Description by {author}\n{}",
                    fence(item.body)
                );
                let mut event =
                    Event::new(repo, number, from.clone(), key.clone(), body, "mention");
                event.trust = level;
                event.person = own;
                event.reply = true;
                event.thread = Some((
                    item.html_url.to_owned(),
                    item.body.to_owned(),
                    item.title.to_owned(),
                ));
                self.wake(&owner.line, event).await
            }
            .await;
            claim.settle(&done);
            return done;
        }
        if own && let Some(pull) = pull.filter(|pull| pull.body.trim().is_empty()) {
            let key = format!("github:described:{repo}#{}", pull.number);
            let Some(claim) = self.claim(&key) else {
                return Ok(());
            };
            let done = self.described(repo, pull, &owner.line, key).await;
            claim.settle(&done);
            return done;
        }
        let triage = lock(&owner.line.book).line.github_repos.get(repo).cloned();
        let Some(triage) = triage.filter(|t| t.triage) else {
            return Ok(());
        };
        if pull.is_some() || own || is_dependency_bot(author) {
            return Ok(());
        }
        let key = format!("github:triage:{repo}#{number}");
        let Some(claim) = self.claim(&key) else {
            return Ok(());
        };
        let done = async {
            let body = format!(
                "{}\n\n### Issue text by {author}\n{}",
                self.describe(repo, number, author).await?,
                fence(item.body)
            );
            let mut event = Event::new(
                repo,
                number,
                from.clone(),
                key.clone(),
                body,
                "new issue to triage",
            );
            event.reply = triage.triage_public;
            event.triage = triage.triage_public;
            event.template = Some(GithubPrompt::Triage);
            let public = match triage.triage_public {
                true => {
                    "This repository allows public triage: you may ask the author for missing details with `reply` and set labels with `labels`."
                }
                false => {
                    "Do not comment or label on GitHub. Bring your suggestion (likely duplicate, labels, missing details) to the person; they apply it."
                }
            };
            event.vars = Some(IndexMap::from([("public".to_owned(), public.to_owned())]));
            self.wake(&owner.line, event).await
        }
        .await;
        claim.settle(&done);
        done
    }

    /// A pull request by the person that was opened with an empty description.
    async fn described(
        self: &Arc<Self>,
        repo: &str,
        pull: &Pull,
        line: &Arc<fl_lines::Line>,
        key: String,
    ) -> Result<()> {
        let number = pull.number;
        let path = format!("/repos/{repo}/pulls/{number}/files?per_page=100");
        let files: Vec<PullFile> = self.list(repo, &path).await?;
        let path = format!("/repos/{repo}/pulls/{number}/commits?per_page=100");
        let commits: Vec<Commit> = self.list(repo, &path).await?;
        let stat: Vec<_> = files
            .iter()
            .map(|f| format!("{} +{} -{}", f.filename, f.additions, f.deletions))
            .collect();
        let log: Vec<_> = commits
            .iter()
            .map(|c| {
                format!(
                    "- {}",
                    c.commit.message.split('\n').next().unwrap_or_default()
                )
            })
            .collect();
        let body = format!(
            "## {repo}#{number}: {}\nThis pull request of the person has no description yet.\n\n### Diff stat\n{}\n\n### Commits\n{}",
            pull.title,
            fence(&stat.join("\n")),
            fence(&log.join("\n"))
        );
        let from = format!("{} on {repo}#{number}", login(&pull.user));
        let reason = "pull request without a description";
        let mut event = Event::new(repo, number, from, key, body, reason);
        event.person = true;
        self.wake(line, event).await
    }
}
