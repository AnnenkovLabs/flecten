//! What the settings window and the handlers of the app ask for.

use std::sync::Arc;

use fl_base::{BoxFuture, Error, Result, strings, time, utf16};
use fl_proto_services::lines::{LinesGitHubRepository, LinesGitHubState, LinesInstallation};
use serde::Serialize;

use crate::channel::GitHub;
use crate::hub::Hub;
use crate::lock;
use crate::permissions::needs;
use crate::schemas::{Comment, Pull, who};

/// An open pull request, for linking one to an Atlas card.
#[derive(Debug, Clone, Serialize)]
pub struct PullLink {
    pub repo: String,
    pub number: i64,
    pub title: String,
    pub url: String,
    /// Always `open`.
    pub state: &'static str,
}

/// One comment, as context for "Fix in Flecten".
#[derive(Debug, Clone, Serialize)]
pub struct CommentContext {
    pub url: String,
    pub author: String,
    pub text: String,
}

impl Hub {
    pub(crate) async fn state(&self) -> Result<LinesGitHubState> {
        let stale = {
            let data = self.app.store.data();
            data.app.is_some() && time::now_ms() - data.refreshed_at > 60_000
        };
        if stale {
            // The window shows what is known when GitHub cannot be asked, and says why.
            if let Err(error) = self.app.refresh().await {
                *lock(&self.failed) = Some(error.message);
            }
        }
        let owners = self.owners(true).await?;
        let data = self.app.store.data().clone();
        let installations = data
            .installations
            .iter()
            .map(|i| LinesInstallation {
                id: i.id,
                account: i.account.clone(),
                repositories: i
                    .repositories
                    .iter()
                    .map(|r| {
                        let owner = owners.get(&r.full_name);
                        LinesGitHubRepository {
                            full_name: r.full_name.clone(),
                            line_id: owner.map(|owner| lock(&owner.line.book).line.id.clone()),
                            project: owner.map(|owner| owner.project.clone()),
                        }
                    })
                    .collect(),
            })
            .collect();
        Ok(LinesGitHubState {
            connected: data.app.is_some(),
            app_slug: data.app.as_ref().map(|app| app.slug.clone()),
            bot_login: data.app.as_ref().map(|app| app.bot_login.clone()),
            person_login: self.app.person(),
            error: lock(&self.failed).clone(),
            needs: needs(&data),
            installations,
        })
    }
}

impl GitHub {
    /// The address of the page that creates the App.
    pub fn connect(&self) -> BoxFuture<'static, Result<String>> {
        self.0.connect()
    }

    /// Forgets the App; gives the page on GitHub where it can be deleted.
    pub fn disconnect(&self) -> BoxFuture<'static, Result<String>> {
        let hub = self.0.clone();
        Box::pin(async move {
            let slug = hub.app.slug();
            let names = vec![crate::KEY.to_owned(), crate::HOOK.to_owned()];
            fl_config::save_secrets(&hub.app.profile, Default::default(), names).await?;
            hub.app.stop();
            hub.app.forget_key();
            {
                let mut data = hub.app.store.data();
                data.app = None;
                data.installations.clear();
                data.etags.clear();
                data.cursors.clear();
                data.updates.clear();
                data.alerts.clear();
                data.person_login = None;
            }
            *lock(&hub.failed) = None;
            hub.app.store.save().await?;
            hub.changed();
            Ok(match slug {
                Some(slug) => format!("https://github.com/settings/apps/{slug}/advanced"),
                None => "https://github.com/settings/apps".to_owned(),
            })
        })
    }

    /// Sets which account is the person's.
    pub fn login(&self, login: &str) -> BoxFuture<'static, Result<()>> {
        let (hub, login) = (self.0.clone(), login.to_owned());
        Box::pin(async move {
            if !(1..=100).contains(&utf16::len(&login)) {
                return Err(Error::invalid("A GitHub login has 1 to 100 characters."));
            }
            hub.app.store.data().person_login = Some(login);
            hub.app.store.save().await?;
            hub.changed();
            Ok(())
        })
    }

    /// Open pull requests of a repository the line owns.
    pub fn pulls(&self, line_id: &str, repo: &str) -> BoxFuture<'static, Result<Vec<PullLink>>> {
        let hub: Arc<Hub> = self.0.clone();
        let (line, repo) = (line_id.to_owned(), repo.to_owned());
        Box::pin(async move {
            let line = hub.home()?.find(&line)?;
            hub.owned_repo(&line, &repo).await?;
            let path = format!("/repos/{repo}/pulls?state=open&per_page=100");
            let pulls: Vec<Pull> = hub.list(&repo, &path).await?;
            Ok(pulls
                .into_iter()
                .map(|p| PullLink {
                    repo: repo.clone(),
                    number: p.number,
                    title: p.title,
                    url: p.html_url,
                    state: "open",
                })
                .collect())
        })
    }

    /// One comment of a repository the line owns.
    pub fn comment_of(
        &self,
        line_id: &str,
        repo: &str,
        id: i64,
    ) -> BoxFuture<'static, Result<CommentContext>> {
        let hub = self.0.clone();
        let (line, repo) = (line_id.to_owned(), repo.to_owned());
        Box::pin(async move {
            let line = hub.home()?.find(&line)?;
            hub.owned_repo(&line, &repo).await?;
            let path = format!(
                "/repos/{}/issues/comments/{id}",
                repo.split('/')
                    .map(strings::encode_uri_component)
                    .collect::<Vec<_>>()
                    .join("/")
            );
            let comment: Comment = hub
                .get(&repo, &path)
                .await?
                .ok_or_else(|| Error::invalid("That comment is gone."))?;
            Ok(CommentContext {
                author: who(&comment.user).to_owned(),
                url: comment.html_url,
                text: comment.body,
            })
        })
    }
}
