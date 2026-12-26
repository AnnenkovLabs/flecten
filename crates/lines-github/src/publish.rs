//! Turns what a sandbox holds into a pull request or a push. The sandbox is only read.

use std::path::Path;

use fl_base::{Abort, Error, Result, hash, utf16};
use fl_lines::{FinishedSandbox, Line};
use serde_json::json;

use crate::git::{Scratch, conflict_names, failure};
use crate::http::Call;
use crate::hub::Hub;
use crate::lock;
use crate::merge::Resolution;
use crate::schemas::{Created, Pull};
use crate::wake::slug;

pub(crate) struct Publish<'a> {
    pub project: &'a str,
    pub sandbox_id: &'a str,
    pub signal: &'a Abort,
}

pub(crate) struct Published {
    pub repo: String,
    pub number: i64,
    pub url: String,
    pub branch: String,
}

struct Context {
    repo: String,
    sandbox: FinishedSandbox,
    base: String,
    token: String,
    url: String,
}

impl Hub {
    async fn publish_context(&self, line: &Line, input: &Publish<'_>) -> Result<Context> {
        let repo = self.repo_of_project(line, input.project).await?;
        let sandbox = line
            .tasks
            .sandbox(input.project, input.sandbox_id, input.signal)
            .await?;
        Ok(Context {
            base: self.default_branch(&repo),
            token: self.app.repo_token(&repo, Some(input.signal)).await?,
            url: self.git_url(&repo),
            repo,
            sandbox,
        })
    }

    /// A new branch off the sandbox's starting commit and a draft pull request for it.
    pub(crate) async fn open_pull(
        &self,
        line: &Line,
        input: Publish<'_>,
        title: &str,
        body: &str,
        closes: Option<i64>,
    ) -> Result<Published> {
        let Context {
            repo,
            sandbox,
            base,
            token,
            url,
        } = self.publish_context(line, &input).await?;
        let scratch = Scratch::open(Some(Path::new(&sandbox.common_dir))).await?;
        let refspec = format!("+refs/heads/{base}:refs/heads/base");
        let fetched = scratch.fetch(&url, &token, &refspec).await?;
        if !fetched.ok {
            return Err(failure(&format!("Could not read {base}"), &fetched));
        }
        // Only commits GitHub already has may be the starting point; local work is never published
        // by accident.
        let args = [
            "merge-base",
            "--is-ancestor",
            &sandbox.base,
            "refs/heads/base",
        ];
        if !scratch.run(&args).await?.ok {
            return Err(Error::invalid(
                "The sandbox starts from commits that are not on GitHub. Push them first.",
            ));
        }
        let sha = self.sandbox_commit(&scratch, &sandbox, title).await?;
        let branch = format!(
            "flecten/{}/{}-{}",
            line.id,
            slug(utf16::head(title, 40)).trim_start_matches('-'),
            utf16::head(&hash::uuid(), 4)
        );
        let refspec = format!("{sha}:refs/heads/{branch}");
        let pushed = scratch.push(&url, &token, &refspec).await?;
        if !pushed.ok {
            return Err(failure("GitHub refused the push", &pushed));
        }
        let closes = closes.map_or_else(String::new, |n| format!("\n\nCloses #{n}"));
        let call = Call {
            body: Some(json!({
                "title": title,
                "head": branch,
                "base": base,
                "draft": true,
                "body": format!("{body}{closes}"),
            })),
            signal: Some(input.signal),
            ..Call::default()
        };
        let path = format!("/repos/{repo}/pulls");
        let made: Option<Created> = self
            .app
            .api
            .send("POST", &path, &token, call)
            .await?
            .json()?;
        let (number, address) = made
            .and_then(|made| Some((made.number?, made.html_url)))
            .ok_or_else(|| Error::invalid("GitHub did not open the pull request."))?;
        let session = lock(&line.book)
            .tasks
            .iter()
            .find(|t| t.sandbox_id.as_deref() == Some(input.sandbox_id))
            .map(|t| t.session_id.clone());
        if let Some(session) = session {
            self.link_card(&repo, number, &address, &session).await?;
        }
        Ok(Published {
            repo,
            number,
            url: address,
            branch,
        })
    }

    /// Adds the sandbox's work to the branch of an open pull request of this repository. Never a
    /// force push.
    pub(crate) async fn push_to_pull(
        &self,
        line: &Line,
        input: Publish<'_>,
        branch: &str,
    ) -> Result<Published> {
        let Context {
            repo,
            sandbox,
            base,
            token,
            url,
        } = self.publish_context(line, &input).await?;
        if branch == base {
            return Err(Error::invalid("Never push to the default branch."));
        }
        let owner = repo.split('/').next().unwrap_or_default();
        let head = fl_base::strings::encode_uri_component(&format!("{owner}:{branch}"));
        let path = format!("/repos/{repo}/pulls?state=open&head={head}");
        let call = Call {
            signal: Some(input.signal),
            ..Call::default()
        };
        let pulls: Option<Vec<Pull>> = self
            .app
            .api
            .send("GET", &path, &token, call)
            .await?
            .json()?;
        let pull = pulls
            .and_then(|pulls| pulls.into_iter().next())
            .ok_or_else(|| {
                Error::invalid(format!("There is no open pull request for {branch}."))
            })?;
        if !pull.head.in_repo(&repo) {
            return Err(Error::invalid(
                "This pull request comes from a fork. Its branch is not ours to push to.",
            ));
        }
        let scratch = Scratch::open(Some(Path::new(&sandbox.common_dir))).await?;
        let refspec = format!("+refs/heads/{branch}:refs/heads/remote");
        let fetched = scratch.fetch(&url, &token, &refspec).await?;
        if !fetched.ok {
            return Err(failure("Could not read the branch", &fetched));
        }
        let name = lock(&line.book).line.name.clone();
        let message = format!("{name}: {}", pull.title);
        let mut sha = self.sandbox_commit(&scratch, &sandbox, &message).await?;
        let merge = self.app.store.data().merges.get(input.sandbox_id).cloned();
        if let Some(merge) = &merge {
            let resolved = Resolution {
                sandbox: &sandbox,
                merge,
                resolved: &sha,
                token: &token,
                url: &url,
            };
            sha = self.resolution(&scratch, resolved).await?;
        } else {
            let tip = scratch.run(&["rev-parse", "refs/heads/remote"]).await?;
            let tip = tip.stdout.trim();
            if tip != sandbox.base {
                // The branch moved since the sandbox was cut: the change is merged onto the new tip.
                let from = format!("--merge-base={}", sandbox.base);
                let args = [
                    "merge-tree",
                    "--write-tree",
                    "--name-only",
                    &from,
                    tip,
                    &sha,
                ];
                let merged = scratch.run(&args).await?;
                if !merged.ok {
                    let files = conflict_names(&merged.stdout).join(", ");
                    let files = if files.is_empty() {
                        "some files"
                    } else {
                        &files
                    };
                    return Err(Error::invalid(format!(
                        "The branch moved and the changes conflict in {files}."
                    )));
                }
                let tree = merged.stdout.split('\n').next().unwrap_or_default().trim();
                sha = self.commit_tree(&scratch, tree, &[tip], &message).await?;
            }
        }
        let refspec = format!("{sha}:refs/heads/{branch}");
        let pushed = scratch.push(&url, &token, &refspec).await?;
        if !pushed.ok {
            return Err(failure("GitHub did not take the push", &pushed));
        }
        if merge.is_some() {
            self.app.store.data().merges.shift_remove(input.sandbox_id);
            self.app.store.save().await?;
        }
        Ok(Published {
            repo,
            number: pull.number,
            url: pull.html_url,
            branch: branch.to_owned(),
        })
    }
}
