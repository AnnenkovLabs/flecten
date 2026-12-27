//! One look at a pull request and what it changes in the link.

use super::*;

impl Inner {
    pub(super) async fn entries(&self) -> Result<Vec<Entry>> {
        let entries = self.options.links.entries().await?;
        Ok(entries
            .into_iter()
            .map(|(session, key, link)| Entry { session, key, link })
            .collect())
    }

    pub(super) async fn read(&self, pull: &Pull) -> Result<PullSnapshot> {
        let repo = GitHubRepo {
            cwd: self.options.project.clone(),
            host: host_of(pull),
            repo: pull.repo.clone(),
            head_repo: None,
        };
        read_pull_snapshot(&repo, pull.number, self.scope.abort()).await
    }

    pub(super) fn put(&self, id: &Id, poll: Polling) {
        if let Some(stored) = self.state().polls.get_mut(id) {
            *stored = poll;
        }
    }

    pub(super) async fn apply(
        self: &Arc<Self>,
        entry: &Entry,
        poll: &mut Polling,
        snapshot: PullSnapshot,
    ) -> Result<()> {
        let now = now_ms();
        let inner = self.clone();
        let generation = entry.link.generation.clone();
        let (session, key) = (entry.session.clone(), entry.key.clone());
        let (timing, timed) = oneshot::channel();
        let edit = Box::new(move |link: &mut StoredLink| {
            if link.generation != generation {
                return;
            }
            let pull = snapshot.detail.pull.clone();
            if !link.watching {
                if let Some(pending) = link.pending.take() {
                    link.pending = Some(current_news(Some(pending), &pull.head_sha));
                }
                link.pull = pull;
                return;
            }
            let moved = link
                .seen
                .as_ref()
                .is_some_and(|seen| seen.head_sha != pull.head_sha);
            let head_at = if moved { Some(now) } else { link.head_at };
            // The checks of a fresh head are still being created.
            let include_checks = head_at.is_none_or(|at| at + PENDING <= now);
            let news = collect_news(
                link.seen.as_ref(),
                &snapshot.detail,
                &snapshot.viewer,
                &snapshot.associations,
                include_checks,
            );
            let ended = news.ended.is_some();
            let suppress = ended && (inner.options.suppress_end)(&session, &key);
            // A failing summary hides a pending check, and a pending one may have none.
            let running = pull.checks == PullChecks::Pending
                || snapshot.detail.checks.iter().any(|check| {
                    matches!(
                        check.state,
                        PullCheckState::Pending | PullCheckState::ActionRequired
                    )
                });
            let delay = if running { PENDING } else { IDLE };
            let _ = timing.send((delay, now + if include_checks { delay } else { PENDING }));
            link.pending = Some(if suppress {
                Vec::new()
            } else {
                let mut items = current_news(link.pending.take(), &news.seen.head_sha);
                items.extend(news.entries);
                items
            });
            link.pull = pull;
            link.watching = !ended;
            link.seen = Some(news.seen);
            link.head_at = head_at;
        });
        self.options
            .links
            .update(&entry.session, &entry.key, edit)
            .await?;
        if let Ok((delay, next)) = timed.await {
            poll.delay = delay;
            poll.next = next;
        }
        Ok(())
    }

    pub(super) async fn failed(
        &self,
        entry: &Entry,
        poll: &mut Polling,
        error: &Error,
    ) -> Result<()> {
        if self.scope.abort().is_aborted() {
            return Ok(());
        }
        poll.failures += 1;
        let terminal = matches!(
            failure_kind(error),
            Some(FailureKind::Auth | FailureKind::NotFound)
        );
        poll.terminal_failures = if terminal {
            poll.terminal_failures + 1
        } else {
            0
        };
        let backoff = poll
            .delay
            .saturating_mul(1 << poll.failures.min(20))
            .min(MAX_BACKOFF);
        poll.next = now_ms() + backoff;
        if poll.terminal_failures < 5 || !entry.link.watching {
            return Ok(());
        }
        let edit = Box::new(|link: &mut StoredLink| {
            if link.watching {
                link.watching = false;
                link.unavailable = Some(true);
                link.pending = Some(vec![state_news(
                    "Flecten can no longer read this pull request.",
                )]);
            }
        });
        self.options
            .links
            .update(&entry.session, &entry.key, edit)
            .await?;
        poll.next = 0;
        poll.failures = 0;
        Ok(())
    }
}

fn state_news(text: &str) -> NewsItem {
    NewsItem {
        text: text.into(),
        kind: NewsKind::State,
        head_sha: None,
    }
}

/// Checks of an older head say nothing about the new one.
fn current_news(pending: Option<Vec<NewsItem>>, head: &str) -> Vec<NewsItem> {
    let mut items = pending.unwrap_or_default();
    items.retain(|item| item.kind != NewsKind::Check || item.head_sha.as_deref() == Some(head));
    items
}
