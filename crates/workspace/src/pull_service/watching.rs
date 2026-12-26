//! Watching a pull request for a chat: what changed since the chat last looked wakes it.

use fl_base::{Abort, Result, hash};
use fl_git::github::{collect_news, read_pull_snapshot};
use fl_ports::GitHubRepo;
use fl_proto_services::git::{PullLinks, PullState};

use super::PullService;
use crate::pull_links::{StoredLink, pull_key};

impl PullService {
    pub(super) async fn watch_pull(
        &self,
        session_id: &str,
        repo: &GitHubRepo,
        number: u64,
        watching: bool,
        signal: Abort,
    ) -> Result<PullLinks> {
        let inner = &self.0;
        let key = pull_key(&repo.repo, number);
        let existing = inner
            .links
            .entries()
            .await?
            .into_iter()
            .find(|(session, other, _)| session == session_id && *other == key)
            .map(|(_, _, link)| link);
        let settled = existing
            .as_ref()
            .is_some_and(|link| link.watching == watching && (watching || !link.has_pending()));
        if settled || self.deleted(session_id) {
            return inner.links.list().await;
        }
        let snapshot = if watching || existing.is_none() {
            Some(read_pull_snapshot(repo, number, &self.signal(&signal)).await?)
        } else {
            None
        };
        if let Some(snapshot) = &snapshot {
            self.link(session_id, snapshot.detail.pull.clone()).await?;
        }
        let seen = snapshot.map(|snapshot| {
            let detail = &snapshot.detail;
            let associations = &snapshot.associations;
            collect_news(None, detail, &snapshot.viewer, associations, true).seen
        });
        let edit = Box::new(move |link: &mut StoredLink| {
            link.watching = watching && link.pull.state == PullState::Open;
            if seen.is_some() {
                link.seen = seen;
            }
            link.pending = Some(Vec::new());
            link.rounds = Some(0);
            link.head_at = None;
            link.unavailable = Some(false);
            link.generation = Some(hash::uuid());
            link.wake_head = Some(link.pull.head_sha.clone());
        });
        let links = inner.links.update(session_id, &key, edit).await?;
        inner.watch.refresh(session_id, &key);
        Ok(links)
    }
}
