//! The one comment a line keeps per issue or pull request.

use fl_base::{Error, Result};
use reqwest::Url;
use serde_json::json;

use crate::http::Call;
use crate::hub::Hub;
use crate::lock;
use crate::schemas::Created;
use crate::store::thread_key;
use crate::wake::thread_id;

const OPEN: &str = "https://annenkovlabs.github.io/flecten/open/";

/// The link that hands a finding back to the person's Flecten. Its fragment holds ids only.
pub fn fix_link(line_id: &str, repo: &str, number: i64, comment: i64) -> String {
    let fields = [
        ("line", line_id.to_owned()),
        ("repo", repo.to_owned()),
        ("number", number.to_string()),
        ("comment", comment.to_string()),
    ];
    let url = Url::parse_with_params(OPEN, fields).ok();
    let fragment = url.as_ref().and_then(Url::query).unwrap_or_default();
    format!("[Fix in Flecten]({OPEN}#{fragment})")
}

impl Hub {
    fn comment_body(&self, repo: &str, number: i64) -> String {
        let key = thread_key(repo, number);
        let Some(record) = self.app.store.data().comments.get(&key).cloned() else {
            return String::new();
        };
        let mut parts = vec![record.text.clone()];
        if record.pull
            && let Some(id) = record.comment_id
        {
            parts.push(fix_link(&record.line_id, repo, number, id));
        }
        if !record.block.is_empty() {
            let block = format!("```text\n{}\n```", record.block);
            parts.push(match record.wrapped {
                true => format!("<details><summary>Progress</summary>\n\n{block}\n\n</details>"),
                false => block,
            });
        }
        let line = self.home().and_then(|home| home.find(&record.line_id));
        parts.push(match line {
            Ok(line) => format!("<sub>Flecten · {}</sub>", lock(&line.book).line.name),
            Err(_) => "<sub>Flecten</sub>".to_owned(),
        });
        parts.retain(|part| !part.is_empty());
        parts.join("\n\n")
    }

    /// Edits the comment; false when GitHub no longer has it.
    async fn edit_comment(&self, repo: &str, number: i64) -> Result<bool> {
        let key = thread_key(repo, number);
        let id = self
            .app
            .store
            .data()
            .comments
            .get(&key)
            .and_then(|r| r.comment_id);
        let Some(id) = id else { return Ok(true) };
        let call = Call {
            body: Some(json!({ "body": self.comment_body(repo, number) })),
            ..Call::default()
        };
        let path = format!("/repos/{repo}/issues/comments/{id}");
        match self.request("PATCH", repo, &path, call).await {
            Ok(_) => Ok(true),
            Err(error) if error.status() == Some(404) => {
                if let Some(record) = self.app.store.data().comments.get_mut(&key) {
                    record.comment_id = None;
                }
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }

    async fn post_comment(&self, line_id: &str, repo: &str, number: i64) -> Result<String> {
        let call = Call {
            body: Some(json!({ "body": self.comment_body(repo, number) })),
            ..Call::default()
        };
        let path = format!("/repos/{repo}/issues/{number}/comments");
        let made: Created = self
            .request("POST", repo, &path, call)
            .await?
            .json()?
            .ok_or_else(|| Error::invalid("GitHub did not post the comment."))?;
        let key = thread_key(repo, number);
        let pull = match self.app.store.data().comments.get_mut(&key) {
            Some(record) => {
                record.comment_id = Some(made.id);
                record.pull
            }
            None => false,
        };
        self.app.store.save().await?;
        if let Ok(line) = self.home()?.find(line_id) {
            let id = thread_id(repo, number);
            let mut book = lock(&line.book);
            if let Some(thread) = book.threads.iter_mut().find(|t| t.id == id) {
                thread.github = Some(fl_proto_services::lines::LinesThreadGithub {
                    comment_id: Some(made.id),
                });
            }
        }
        // The link needs the comment's own id, so it is added once the comment exists.
        if pull {
            self.edit_comment(repo, number).await?;
        }
        Ok(made.html_url)
    }

    /// Writes the line's text: the first call creates the comment, later calls edit it. Gives the
    /// address of a new one.
    pub(crate) async fn reply(
        &self,
        line_id: &str,
        repo: &str,
        number: i64,
        text: String,
        pull: bool,
    ) -> Result<Option<String>> {
        let _turn = self.comment_writes.lock().await;
        let posted = {
            let mut data = self.app.store.data();
            let record = data.comments.entry(thread_key(repo, number)).or_default();
            // Whoever replies now owns the comment, even if another line made it.
            record.line_id = line_id.to_owned();
            record.text = text;
            record.pull = pull;
            record.updated_at = Some(fl_base::time::now_ms());
            record.wrapped = record.settled && !record.block.is_empty();
            record.comment_id.is_some()
        };
        if posted && self.edit_comment(repo, number).await? {
            self.app.store.save().await?;
            return Ok(None);
        }
        self.post_comment(line_id, repo, number).await.map(Some)
    }

    /// Rewrites the comment after the progress block changed. Nothing is created before the line has
    /// replied.
    pub(crate) async fn refresh_comment(&self, repo: &str, number: i64) -> Result<()> {
        let _turn = self.comment_writes.lock().await;
        self.edit_comment(repo, number).await.map(|_| ())
    }
}
