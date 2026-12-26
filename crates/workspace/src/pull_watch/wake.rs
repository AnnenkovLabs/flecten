//! Waking a chat with the news that waits for it.

use super::*;

impl Inner {
    pub(super) async fn wake(self: &Arc<Self>, entry: &Entry, poll: &mut Polling) -> Result<()> {
        let session = entry.session.clone();
        self.state().sending.insert(session.clone());
        let sent = self.take_news(entry).await;
        let (previous, message) = match sent {
            Ok(Some(sent)) if self.live() => sent,
            other => {
                self.state().sending.remove(&session);
                return other.map(drop);
            }
        };
        if previous.unavailable == Some(true) {
            poll.next = now_ms() + UNWATCHED;
        }
        let origin = Origin {
            starting: true,
            ..Origin::default()
        };
        self.state().origin.insert(session.clone(), origin);
        let run = RunCommand {
            prompt: message,
            session_id: Some(session.clone()),
            internal: true,
            ..RunCommand::default()
        };
        let send = (self.options.send)(RoutedCommand {
            session_id: Some(session),
            command: Command::Run(Box::new(run)),
        });
        let inner = self.clone();
        let (session, key) = (entry.session.clone(), entry.key.clone());
        // The run goes on for as long as the chat works; the reader of the repository does not.
        fl_base::task::spawn(
            "run of a watched pull request",
            Box::pin(async move {
                if let Err(error) = send.await {
                    let restored = inner.restore(&session, &key, previous, error).await;
                    inner.report(restored);
                }
                inner.state().sending.remove(&session);
                Inner::kick(&inner);
            }),
        );
        Ok(())
    }

    /// Takes the waiting news and writes the message about them.
    pub(super) async fn take_news(&self, entry: &Entry) -> Result<Option<(StoredLink, String)>> {
        let (give, taken) = oneshot::channel();
        let trusted = self.options.trusted.clone();
        let abort = self.scope.abort().clone();
        let edit = Box::new(move |link: &mut StoredLink| {
            if !link.has_pending() || abort.is_aborted() || !trusted() {
                return;
            }
            let previous = link.clone();
            let pending = link.pending.take().unwrap_or_default();
            let comments_only = pending.iter().all(|item| item.kind == NewsKind::Comment)
                && link
                    .wake_head
                    .as_ref()
                    .is_none_or(|head| *head == link.pull.head_sha);
            let rounds = if comments_only {
                link.rounds.unwrap_or(0) + 1
            } else {
                0
            };
            let paused = rounds >= MAX_COMMENT_ROUNDS;
            let mut items: Vec<String> = pending.into_iter().map(|item| item.text).collect();
            if paused {
                items.push("Flecten paused the watch after 10 rounds of comments.".into());
            }
            let message = watch_prompt(&link.pull, &items);
            link.rounds = Some(rounds);
            link.wake_head = Some(link.pull.head_sha.clone());
            link.watching &= !paused;
            link.pending = Some(Vec::new());
            link.unavailable = Some(false);
            link.news = Some(PullNews {
                at: iso(now_ms()),
                items,
            });
            let _ = give.send((previous, message));
        });
        self.options
            .links
            .update(&entry.session, &entry.key, edit)
            .await?;
        Ok(taken.await.ok())
    }

    /// Puts the news back after a run that did not start.
    pub(super) async fn restore(
        &self,
        session: &str,
        key: &str,
        previous: StoredLink,
        error: Error,
    ) -> Result<()> {
        self.state().origin.remove(session);
        if self.scope.abort().is_aborted() {
            return Ok(());
        }
        let edit = Box::new(move |link: &mut StoredLink| {
            if link.generation != previous.generation {
                return;
            }
            let mut pending = previous.pending.unwrap_or_default();
            pending.extend(link.pending.take().unwrap_or_default());
            link.news = previous.news;
            link.watching = previous.watching;
            link.rounds = previous.rounds;
            link.wake_head = previous.wake_head;
            link.unavailable = previous.unavailable;
            link.pending = Some(pending);
        });
        self.options.links.update(session, key, edit).await?;
        let id = (session.to_owned(), key.to_owned());
        if let Some(poll) = self.state().polls.get_mut(&id) {
            poll.next = now_ms() + PENDING;
            poll.failures = 1;
        }
        (self.options.error)(error);
        Ok(())
    }
}

fn watch_prompt(pull: &Pull, items: &[String]) -> String {
    let line = |text: &str| text.replace(['\r', '\n'], " ");
    let title = format!("{}#{}: {}", pull.repo, pull.number, pull.title);
    let mut lines = vec![
        prompt!("pull-request-watch.md", trim).to_string(),
        String::new(),
        "# Pull request".into(),
        redact(&line(&title)).into_owned(),
        redact(&pull.url).into_owned(),
        format!("Branch: {}", redact(&line(&pull.head))),
        format!("Head commit: {}", redact(&line(&pull.head_sha))),
        String::new(),
        "# News".into(),
    ];
    lines.extend(items.iter().map(|item| format!("- {item}")));
    lines.join("\n")
}
