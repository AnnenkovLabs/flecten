//! One line: its book, memory, chat, tasks and watches.

use std::sync::Arc;
use std::time::Duration;

use fl_atlas::lines::{Book, Journal, Ledger, LedgerKey, Memory, Owed};
use fl_base::{Abort, BoxFuture, Result, utf16};
use fl_events::command::RunCommand;
use fl_events::{Command, RoutedCommand, command::StopMode};
use fl_proto_services::atlas::LocalAtlasSpace;
use fl_proto_services::lines::{LinesDecision, LinesJournalKind, LinesLine};
use std::sync::{Mutex, OnceLock};

use crate::jobs::Jobs;
use crate::lock;
use crate::runtime::LinesRuntime;
use crate::snoozes::Snoozes;
use crate::tasks::{TaskDeps, Tasks};
use crate::voice::Voice;

/// How much of what woke the line its journal keeps.
pub(crate) const EXCERPT: usize = 300;
const STOP_TASKS: Duration = Duration::from_secs(20);

/// A line at work.
pub struct Line {
    pub home: Arc<LinesRuntime>,
    pub id: String,
    /// The session of its chat.
    pub session_id: String,
    pub book: Book,
    pub tasks: Arc<Tasks>,
    pub memory: Memory,
    /// Stops when the line is removed or everything ends.
    pub signal: Abort,
    pub(crate) snoozes: Snoozes,
    pub(crate) voice: Voice,
    /// Rows whose turn the last process left waiting or half done.
    pub(crate) left: Mutex<Vec<String>>,
    /// Whether this machine can have Flamewake at all. Asked once: the tool list must not move.
    pub(crate) desktop: OnceLock<bool>,
    jobs: Jobs,
}

impl Line {
    /// Loads a line from its folder.
    pub(crate) fn new(home: &Arc<LinesRuntime>, config: LinesLine) -> Result<Arc<Self>> {
        let options = &home.options;
        let ledger = Ledger::new(&options.cwd, config, home.on_change())?;
        let (id, session_id) = (ledger.line.id.clone(), ledger.session_id.clone());
        let snoozes = Snoozes::read(&ledger)?;
        // Read now: rows written from here on belong to turns of this process.
        let left = ledger
            .journal
            .iter()
            .filter(|row| row.owed.as_ref().is_some_and(|owed| owed.at.is_none()))
            .map(|row| row.id.clone())
            .collect();
        let book: Book = Arc::new(Mutex::new(ledger));
        let books = {
            let home = Arc::downgrade(home);
            move || {
                home.upgrade()
                    .map(|home| home.lines())
                    .unwrap_or_default()
                    .iter()
                    .map(|line| line.book.clone())
                    .collect::<Vec<_>>()
            }
        };
        let renamed = {
            let home = Arc::downgrade(home);
            move |project: &str, from: &str, to: &str| {
                let github = home.upgrade().and_then(|home| home.github().cloned());
                if let Some(github) = github {
                    github.move_progress(project, from, to);
                }
            }
        };
        let deps = TaskDeps {
            daemon: options.daemon.clone(),
            books: Arc::new(books.clone()),
            renamed: Arc::new(renamed),
            stays_inside: options.stays_inside.clone(),
        };
        let lines = move || books().iter().map(|book| lock(book).line.clone()).collect();
        let space = options.atlas.space(Some(LocalAtlasSpace::Personal))?;
        Ok(Arc::new(Self {
            id,
            session_id,
            tasks: Arc::new(Tasks::new(book.clone(), deps)?),
            memory: Memory::new(book.clone(), space, Arc::new(lines)),
            book,
            snoozes,
            voice: Voice::new(),
            left: Mutex::new(left),
            desktop: OnceLock::new(),
            jobs: Jobs::new(),
            signal: Abort::new(),
            home: home.clone(),
        }))
    }

    pub(crate) async fn init(&self) -> Result<()> {
        self.memory.create().await?;
        let saving = lock(&self.book).save(&[
            LedgerKey::Threads,
            LedgerKey::Tasks,
            LedgerKey::Watches,
            LedgerKey::Journal,
            LedgerKey::Channels,
            LedgerKey::Digest,
        ]);
        saving.await
    }

    /// Stopped by its own pause, by pause all, or because Lines is off.
    pub fn paused(&self) -> bool {
        self.home.paused() || !self.home.settings().enabled || lock(&self.book).channels.paused
    }

    /// Lets work of this line go on beside the call.
    pub fn background(&self, job: BoxFuture<'static, Result<()>>) {
        self.home
            .watched(Some((self.jobs.running(), self.signal.clone())), job);
    }

    /// Starts a turn that nobody but the harness asked for, and tells how it ended. The row is
    /// queued for writing by the call itself, so what the caller writes next comes after it.
    pub(crate) fn internal(
        self: &Arc<Self>,
        kind: LinesJournalKind,
        reason: &str,
        prompt: String,
        due: Option<i64>,
    ) -> BoxFuture<'static, Result<LinesDecision>> {
        let line = self.clone();
        let mut row = Journal::new(kind, "system", reason, LinesDecision::Woke);
        row.entry.excerpt = Some(utf16::head(&prompt, EXCERPT).to_owned());
        // A digest keeps its items until they were told, so the next one carries them.
        if kind != LinesJournalKind::Digest {
            row.owed = Some(Owed {
                prompt: prompt.clone(),
                tries: 0,
                at: None,
            });
        }
        let written = {
            let mut book = lock(&line.book);
            let entry = book.entry(row);
            entry.map(|entry| (entry, book.save(&[LedgerKey::Journal])))
        };
        Box::pin(async move {
            let (entry, saving) = written?;
            saving.await?;
            line.run(&entry, internal_run(prompt), due).await
        })
    }

    /// Ends the line; `removed` also stops its tasks.
    pub(crate) fn stop(self: &Arc<Self>, removed: bool) -> BoxFuture<'static, Result<()>> {
        let line = self.clone();
        Box::pin(async move {
            line.signal.cancel();
            let talks = lock(&line.book).current.is_some();
            let mut stopped = Ok(());
            if talks {
                let stop = RoutedCommand {
                    session_id: Some(line.session_id.clone()),
                    command: Command::Stop {
                        mode: Some(StopMode::Force),
                        worker_only: false,
                    },
                };
                stopped = line.home.options.pool.send(stop).await.map(|_| ());
            }
            line.voice.settled().await;
            if removed {
                line.tasks.stop_all(&Abort::timeout(STOP_TASKS)).await?;
            }
            // Background work still writes to the files of the line.
            line.jobs.settled().await;
            let files = lock(&line.book).files.clone();
            files.settled().await;
            stopped
        })
    }
}

/// A run of the harness instead of the person.
pub(crate) fn internal_run(prompt: String) -> RunCommand {
    RunCommand {
        prompt,
        internal: true,
        ..RunCommand::default()
    }
}
