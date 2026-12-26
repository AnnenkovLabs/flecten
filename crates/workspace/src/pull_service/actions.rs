//! What the panel and the `github` tool do with pull requests.

use std::path::Path;
use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Error, Result, codes, hash};
use fl_git::git::{ActionDeps, SandboxBranch, run_git_action};
use fl_git::github::{
    FailureKind, OpenPullOptions, act, failure, list_pulls, open_pull, read_pull, review,
    update_pull,
};
use fl_ports::{
    GitHubRepo, PullCreate, PullCreated, PullInvolvement, PullListOptions, PullListState,
    PullRequests, PullReview, PullUpdate,
};
use fl_proto_services::git::{
    GitAction, GitRun, Pull, PullAct, PullDetail, PullLinks, PullOperation, PullState,
};

use super::{PullService, lock};
use crate::pull_links::{StoredLink, pull_key};

const PANEL_LIMIT: usize = 50;

impl PullService {
    /// Runs a change and brings the links of every chat up to date with its result.
    async fn changed(
        &self,
        repo: &GitHubRepo,
        number: u64,
        source: Option<&str>,
        operation: BoxFuture<'_, Result<PullDetail>>,
        ends: bool,
    ) -> Result<PullDetail> {
        let key = pull_key(&repo.repo, number);
        let suppression = (key.clone(), source.map(str::to_owned));
        if ends {
            lock(&self.0.chats).suppressed.push(suppression.clone());
        }
        let done = self.apply_change(&key, source, operation, ends).await;
        self.recheck();
        if ends {
            let suppressed = &mut lock(&self.0.chats).suppressed;
            if let Some(at) = suppressed.iter().position(|item| *item == suppression) {
                suppressed.remove(at);
            }
        }
        done
    }

    async fn apply_change(
        &self,
        key: &str,
        source: Option<&str>,
        operation: BoxFuture<'_, Result<PullDetail>>,
        ends: bool,
    ) -> Result<PullDetail> {
        let detail = operation.await?;
        for (session, other, _) in self.0.links.entries().await? {
            if other != key {
                continue;
            }
            let suppress = ends
                && detail.pull.state != PullState::Open
                && source.is_none_or(|source| source == session);
            let pull = detail.pull.clone();
            let edit = Box::new(move |link: &mut StoredLink| {
                link.pull = pull;
                if suppress {
                    link.watching = false;
                    link.pending = Some(Vec::new());
                }
            });
            self.0.links.update(&session, key, edit).await?;
        }
        Ok(detail)
    }

    async fn target_of(
        &self,
        path: &Path,
        number: Option<u64>,
        signal: &Abort,
    ) -> Result<(GitHubRepo, u64)> {
        let status = self.local(path, signal).await?;
        let repo = self.repository(&status, signal).await?;
        if let Some(number) = number {
            return Ok((repo, number));
        }
        let found = match &status.branch {
            Some(branch) if !branch.is_empty() => {
                Self::branch_pull(&repo, branch, &self.signal(signal), false).await?
            }
            _ => None,
        };
        let pull = found
            .ok_or_else(|| failure(FailureKind::NotFound, "This branch has no pull request."))?;
        Ok((repo, pull.number))
    }

    async fn list_of(
        &self,
        path: &Path,
        options: &PullListOptions,
        signal: &Abort,
    ) -> Result<(GitHubRepo, Vec<Pull>)> {
        let status = self.local(path, signal).await?;
        let repo = self.repository(&status, signal).await?;
        let pulls = list_pulls(&repo, options, &self.signal(signal)).await?;
        Ok((repo, pulls))
    }

    /// The `pulls.list` command, of the folder of the chat.
    pub fn list_pulls(
        &self,
        session_id: Option<String>,
        state: PullListState,
        involvement: Option<PullInvolvement>,
        query: Option<String>,
    ) -> BoxFuture<'static, Result<Vec<Pull>>> {
        let service = self.clone();
        Box::pin(async move {
            let options = PullListOptions {
                state,
                involvement,
                query,
                limit: PANEL_LIMIT,
            };
            let path = service.folder(session_id.as_deref());
            let signal = Abort::new();
            Ok(service.list_of(&path, &options, &signal).await?.1)
        })
    }

    pub fn get(
        &self,
        number: u64,
        session_id: Option<String>,
    ) -> BoxFuture<'static, Result<PullDetail>> {
        let service = self.clone();
        Box::pin(async move {
            let path = service.folder(session_id.as_deref());
            let signal = Abort::new();
            let (repo, _) = service.target_of(&path, Some(number), &signal).await?;
            read_pull(&repo, number, &service.0.lifetime).await
        })
    }

    /// The `pulls.act` command.
    pub fn act_on(&self, action: PullAct) -> BoxFuture<'static, Result<PullDetail>> {
        let service = self.clone();
        Box::pin(async move {
            let path = service.folder(action.session_id.as_deref());
            let signal = Abort::new();
            let (repo, _) = service
                .target_of(&path, Some(action.number), &signal)
                .await?;
            service.act(&repo, action, None, signal).await
        })
    }

    pub fn link_number(
        &self,
        session_id: String,
        number: u64,
    ) -> BoxFuture<'static, Result<PullLinks>> {
        let service = self.clone();
        Box::pin(async move {
            let detail = service.get(number, Some(session_id.clone())).await?;
            service.link(&session_id, detail.pull).await?;
            service.0.links.list().await
        })
    }

    pub fn unlink(&self, session_id: String, number: u64) -> BoxFuture<'static, Result<PullLinks>> {
        let links = self.0.links.clone();
        Box::pin(async move {
            let entries = links.entries().await?;
            let found = entries
                .into_iter()
                .find(|(session, _, link)| *session == session_id && link.pull.number == number);
            match found {
                Some((_, key, _)) => links.unlink(&session_id, &key).await,
                None => links.list().await,
            }
        })
    }

    /// The `pulls.watch` command.
    pub fn watch(
        &self,
        session_id: String,
        number: u64,
        watching: bool,
    ) -> BoxFuture<'static, Result<PullLinks>> {
        let service = self.clone();
        Box::pin(async move {
            let path = service.folder(Some(&session_id));
            let signal = Abort::new();
            let (repo, _) = service.target_of(&path, Some(number), &signal).await?;
            service
                .watch_pull(&session_id, &repo, number, watching, signal)
                .await
        })
    }

    async fn push_and_open(
        &self,
        path: &Path,
        session_id: &str,
        input: PullCreate,
        signal: Abort,
    ) -> Result<PullCreated> {
        let signal = self.signal(&signal);
        let status = self.local(path, &signal).await?;
        let repo = self.repository(&status, &signal).await?;
        let base = input.base.or(status.default_branch.clone());
        let Some(base) = base.filter(|base| !base.is_empty()) else {
            return Err(Error::invalid("The default branch could not be found."));
        };
        let Some(branch) = status
            .branch
            .filter(|branch| !branch.is_empty() && *branch != base)
        else {
            return Err(Error::invalid("A pull request needs its own branch."));
        };
        let sandbox = self
            .0
            .manager
            .for_session(session_id)
            .filter(|record| Path::new(&record.path) == path)
            .map(|record| {
                let registry = self.0.registry.clone();
                SandboxBranch {
                    id: record.id.clone(),
                    rename: Arc::new(move |branch| {
                        let mut record = record.clone();
                        record.branch = branch;
                        Box::pin(std::future::ready(registry.save(&record)))
                    }),
                }
            });
        let push = GitRun::Run {
            action_id: hash::uuid(),
            session_id: None,
            action: GitAction::Push,
            expected_branch: Some(branch.clone()),
            message: None,
            paths: None,
            new_branch: None,
            draft: None,
        };
        let opener = self.clone();
        let deps = ActionDeps {
            cwd: path.to_owned(),
            signal: signal.clone(),
            progress: Arc::new(|_, _| {}),
            generate: Arc::new(|_, _, _| {
                let refused = Error::new(codes::INTERNAL, "Push does not generate text.");
                Box::pin(std::future::ready(Err(refused)))
            }),
            open_pull: Arc::new(move |input| opener.open(input)),
            sandbox,
        };
        let pushed = run_git_action(push, deps).await?;
        (self.0.options.git_changed)(path.to_owned());
        let options = OpenPullOptions {
            cwd: path.to_owned(),
            repo,
            head: pushed.branch.unwrap_or(branch),
            base,
            title: input.title,
            body: input.body,
            draft: input.draft,
        };
        let result = open_pull(options, &signal).await;
        self.recheck();
        let result = result?;
        self.link(session_id, result.pull.clone()).await?;
        Ok(result)
    }
}

impl PullRequests for PullService {
    fn target<'a>(
        &'a self,
        path: &'a Path,
        number: Option<u64>,
        signal: Abort,
    ) -> BoxFuture<'a, Result<(GitHubRepo, u64)>> {
        Box::pin(async move { self.target_of(path, number, &signal).await })
    }

    fn list<'a>(
        &'a self,
        path: &'a Path,
        options: PullListOptions,
        signal: Abort,
    ) -> BoxFuture<'a, Result<(GitHubRepo, Vec<Pull>)>> {
        Box::pin(async move { self.list_of(path, &options, &signal).await })
    }

    fn create<'a>(
        &'a self,
        path: &'a Path,
        session_id: &'a str,
        input: PullCreate,
        signal: Abort,
    ) -> BoxFuture<'a, Result<PullCreated>> {
        Box::pin(self.push_and_open(path, session_id, input, signal))
    }

    fn act<'a>(
        &'a self,
        repo: &'a GitHubRepo,
        action: PullAct,
        session_id: Option<&'a str>,
        signal: Abort,
    ) -> BoxFuture<'a, Result<PullDetail>> {
        Box::pin(async move {
            let number = action.number;
            let ends = match &action.operation {
                PullOperation::Close => true,
                PullOperation::Merge { auto, .. } => *auto != Some(true),
                _ => false,
            };
            let signal = self.signal(&signal);
            let operation = Box::pin(async { act(repo, &action, &signal).await });
            self.changed(repo, number, session_id, operation, ends)
                .await
        })
    }

    fn update<'a>(
        &'a self,
        repo: &'a GitHubRepo,
        number: u64,
        update: PullUpdate,
        session_id: &'a str,
        signal: Abort,
    ) -> BoxFuture<'a, Result<PullDetail>> {
        Box::pin(async move {
            let ends = update.state == Some(fl_ports::PullOpenState::Closed);
            let signal = self.signal(&signal);
            let operation = Box::pin(async { update_pull(repo, number, &update, &signal).await });
            self.changed(repo, number, Some(session_id), operation, ends)
                .await
        })
    }

    fn review<'a>(
        &'a self,
        repo: &'a GitHubRepo,
        number: u64,
        input: PullReview,
        signal: Abort,
    ) -> BoxFuture<'a, Result<PullDetail>> {
        Box::pin(async move {
            let signal = self.signal(&signal);
            let operation = Box::pin(async { review(repo, number, &input, &signal).await });
            self.changed(repo, number, None, operation, false).await
        })
    }

    fn set_watch<'a>(
        &'a self,
        session_id: &'a str,
        repo: &'a GitHubRepo,
        number: u64,
        watching: bool,
        signal: Abort,
    ) -> BoxFuture<'a, Result<PullLinks>> {
        Box::pin(self.watch_pull(session_id, repo, number, watching, signal))
    }
}
