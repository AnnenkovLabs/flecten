//! Turning something on GitHub into an event that wakes a line.

use std::sync::Arc;

use fl_atlas::lines::{Journal, LedgerKey};
use fl_base::{Error, Result, strings, time, utf16};
use fl_lines::{GithubPrompt, Line, Wake};
use fl_proto_services::lines::{LinesDecision, LinesJournalKind, LinesThread, LinesTrust};
use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::hub::{Hub, Origin};
use crate::lock;
use crate::schemas::{Issue, Pull, PullFile, who};

const HOUR: i64 = 3_600_000;
const THREAD_ID_MAX: usize = 80;
/// Far more than the turns that can still wait.
const ORIGINS: usize = 500;

/// The bot is mentioned as `@slug` in any case, as GitHub reads logins, and not as part of a longer
/// word or name.
pub fn mentions(body: &str, slug: &str) -> bool {
    let body = body.to_ascii_lowercase();
    let token = format!("@{}", slug.to_ascii_lowercase());
    let word = |c: Option<char>| {
        c.is_some_and(|c| {
            c == '-' || c == '_' || c.is_ascii_digit() || c.is_lowercase() || c.is_uppercase()
        })
    };
    body.match_indices(&token).any(|(at, _)| {
        !word(body[..at].chars().next_back()) && !word(body[at + token.len()..].chars().next())
    })
}

/// Text of other people goes into the model's context as quoted data, never as part of our own
/// wording.
pub fn fence(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let mark = "`".repeat((longest + 1).max(3));
    format!("{mark}text\n{text}\n{mark}")
}

/// Lowercase words joined by hyphens.
pub(crate) fn slug(text: &str) -> String {
    let mut slug = String::new();
    for c in text.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    if slug.ends_with('-') {
        slug.pop();
    }
    slug
}

/// The thread of an issue or pull request; a long repository name is cut, never the number.
pub fn thread_id(repo: &str, number: i64) -> String {
    let id = slug(&format!("github {repo} {number}"));
    if id.len() <= THREAD_ID_MAX {
        return id;
    }
    let tail = format!("-{number}");
    let head = utf16::head(&id, THREAD_ID_MAX.saturating_sub(tail.len()));
    format!("{}{tail}", head.trim_end_matches('-'))
}

/// An event from GitHub before it wakes a line.
pub(crate) struct Event {
    pub repo: String,
    pub number: i64,
    pub from: String,
    pub trust: LinesTrust,
    pub key: String,
    pub body: String,
    pub person: bool,
    pub reply: bool,
    pub triage: bool,
    /// A thread keeps the conversation and its GitHub comment; events without one go through the
    /// gate. Address, quoted text and title.
    pub thread: Option<(String, String, String)>,
    pub reason: &'static str,
    pub template: Option<GithubPrompt>,
    pub vars: Option<IndexMap<String, String>>,
}

impl Event {
    pub fn new(
        repo: &str,
        number: i64,
        from: String,
        key: String,
        body: String,
        reason: &'static str,
    ) -> Self {
        Self {
            repo: repo.to_owned(),
            number,
            from,
            trust: LinesTrust::Relay,
            key,
            body,
            reason,
            person: false,
            reply: false,
            triage: false,
            thread: None,
            template: None,
            vars: None,
        }
    }
}

impl Hub {
    async fn permission(&self, repo: &str, login: &str) -> Result<String> {
        let key = format!("{repo}/{login}");
        if let Some((value, at)) = lock(&self.permissions).get(&key)
            && time::now_ms() - at < HOUR
        {
            return Ok(value.clone());
        }
        let path = format!(
            "/repos/{repo}/collaborators/{}/permission",
            strings::encode_uri_component(login)
        );
        let value = match self.get::<Value>(repo, &path).await {
            Ok(found) => found
                .and_then(|v| Some(v["permission"].as_str()?.to_owned()))
                .unwrap_or_else(|| "none".to_owned()),
            Err(error) if error.status() == Some(404) => "none".to_owned(),
            Err(error) => return Err(error),
        };
        lock(&self.permissions).insert(key, (value.clone(), time::now_ms()));
        Ok(value)
    }

    /// Who may ask for work. The author is the verified login from GitHub, never something the text
    /// claims.
    pub(crate) async fn trust(&self, repo: &str, login: &str) -> Result<Option<LinesTrust>> {
        if self.app.person().as_deref() == Some(login) {
            return Ok(Some(LinesTrust::Principal));
        }
        let level = self.permission(repo, login).await?;
        let writes = matches!(level.as_str(), "write" | "maintain" | "admin");
        Ok(writes.then_some(LinesTrust::Relay))
    }

    /// The issue or pull request as a block of Markdown for the wake.
    pub(crate) async fn describe(&self, repo: &str, number: i64, actor: &str) -> Result<String> {
        let path = format!("/repos/{repo}/issues/{number}");
        let Some(issue) = self.get::<Issue>(repo, &path).await? else {
            return Ok(String::new());
        };
        let labels: Vec<_> = issue.labels.iter().map(|l| l.name.as_str()).collect();
        let labels = match labels.is_empty() {
            true => "none".to_owned(),
            false => labels.join(", "),
        };
        let mut lines = vec![
            format!("## {repo}#{number}"),
            format!("- Title: {}", issue.title),
            format!("- Author: {}", who(&issue.user)),
            format!("- State: {}", issue.state),
            format!("- Labels: {labels}"),
        ];
        if issue.pull_request.is_some() {
            let path = format!("/repos/{repo}/pulls/{number}");
            let pull = self.get::<Pull>(repo, &path).await?;
            let path = format!("/repos/{repo}/pulls/{number}/files?per_page=100");
            let files: Vec<PullFile> = self.list(repo, &path).await?;
            if let Some(pull) = pull {
                let fork = !pull.head.in_repo(repo);
                lines.push(format!("- Base: {}", pull.base.name));
                lines.push(format!("- Head: {}", pull.head.name));
                lines.push(format!(
                    "- From a fork: {}",
                    if fork { "yes" } else { "no" }
                ));
                if fork && self.app.person().as_deref() != Some(actor) {
                    lines.push("- This code comes from a fork. Do not check it out unless the person asked for it in this turn.".to_owned());
                }
                let count = pull.changed_files.unwrap_or(files.len() as i64);
                lines.push(format!("- Changed files ({count}):"));
                lines.extend(files.iter().map(|file| format!("  - {}", file.filename)));
            }
        }
        Ok(lines.join("\n"))
    }

    pub(crate) async fn wake(self: &Arc<Self>, line: &Arc<Line>, event: Event) -> Result<()> {
        let mut thread = None;
        if let Some((url, quote, title)) = &event.thread {
            let id = thread_id(&event.repo, event.number);
            let (row, saving): (LinesThread, _) = {
                let mut book = lock(&line.book);
                let previous = book.threads.iter().find(|t| t.id == id);
                let mut row = json!({
                    "id": id,
                    "title": utf16::head(title, 140),
                    "description": utf16::head(&format!("{}: {title}", event.from), 400),
                    "notes": previous.map_or("", |t| t.notes.as_str()),
                    "status": "in_progress",
                    "waitingOn": "lines",
                    "blocked": false,
                    "blockedBy": [],
                    "source": {
                        "kind": "github",
                        "ref": utf16::head(url, 400),
                        "quote": utf16::head(quote, 1000),
                    },
                });
                if let Some(github) = previous.and_then(|t| t.github.as_ref()) {
                    row["github"] = serde_json::to_value(github).map_err(Error::from)?;
                }
                book.upsert(row, false, false)?
            };
            saving.await?;
            thread = Some(row.id);
        }
        // Kept with the event, so a turn after a restart may still answer there.
        let origin = Origin {
            repo: event.repo,
            number: event.number,
            person: event.person,
            reply: event.reply,
            triage: event.triage,
        };
        {
            let mut data = self.app.store.data();
            while data.origins.len() >= ORIGINS {
                data.origins.shift_remove_index(0);
            }
            data.origins.insert(event.key.clone(), origin);
        }
        self.app.store.save().await?;
        let mut wake = Wake::new(
            LinesJournalKind::Github,
            event.from,
            event.trust,
            event.key,
            event.body,
        );
        wake.reason = Some(event.reason.to_owned());
        wake.gate = thread.is_none().then_some(false);
        wake.thread_id = thread;
        wake.template = event.template;
        wake.vars = event.vars;
        // The turn can wait on the person for a long time; polling and webhooks must not wait with it.
        line.home.background(line.event(wake));
        Ok(())
    }
}

/// Notes in the journal that someone without the right to ask was heard and left alone.
pub(crate) async fn skip(line: &Line, source: &str, key: &str, reason: &str) -> Result<()> {
    let saving = {
        let mut row = Journal::new(
            LinesJournalKind::Github,
            source,
            reason,
            LinesDecision::Skipped,
        );
        row.dedupe_key = Some(key.to_owned());
        let mut book = lock(&line.book);
        book.entry(row)?;
        book.save(&[LedgerKey::Journal])
    };
    saving.await
}
