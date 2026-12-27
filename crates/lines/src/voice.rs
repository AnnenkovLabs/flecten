//! The turns of a line: one at a time, whoever starts them.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use fl_atlas::lines::{Journal, LedgerKey, MINUTE, attached};
use fl_base::{Abort, BoxFuture, Error, Result, Serializer, time};
use fl_events::command::{QueueAdd, RunCommand};
use fl_events::message_time::VOICE_SHARE_MIN;
use fl_events::queue::QueueItemMode;
use fl_events::run_result::RunStopReason;
use fl_events::{Command, RoutedCommand};
use fl_proto_services::lines::{
    LinesContext, LinesDecision, LinesInput, LinesJournalKind, LinesMessageOrigin,
};

use crate::line::Line;
use crate::lock;
use crate::owed::after_error;

/// The turn of a line that goes on now.
pub(crate) struct Voice {
    turns: Serializer,
    /// Stops once the running turn has started, or has ended without a start.
    started: Mutex<Abort>,
    /// The provider refused the running turn.
    provider_failed: AtomicBool,
    /// The last turn ended in an error, and not by a stop or a limit.
    erred: AtomicBool,
    /// The turn is tried again with the fallback model.
    fallback: AtomicBool,
    /// A turn the chat started by itself: its row, and a signal that it has ended.
    own: Mutex<Option<(String, Abort)>>,
}

impl Voice {
    pub fn new() -> Self {
        Self {
            turns: Serializer::new(),
            started: Mutex::new(Abort::new()),
            provider_failed: AtomicBool::new(false),
            erred: AtomicBool::new(false),
            fallback: AtomicBool::new(false),
            own: Mutex::new(None),
        }
    }

    pub fn has_started(&self) {
        lock(&self.started).cancel();
    }

    pub fn provider_failed(&self) {
        self.provider_failed.store(true, Ordering::SeqCst);
    }

    pub fn uses_fallback(&self) -> bool {
        self.fallback.load(Ordering::SeqCst)
    }

    fn begin(&self) {
        *lock(&self.started) = Abort::new();
        self.provider_failed.store(false, Ordering::SeqCst);
        self.erred.store(false, Ordering::SeqCst);
    }

    fn end(&self) {
        self.has_started();
        self.fallback.store(false, Ordering::SeqCst);
    }

    fn own(&self) -> Option<(String, Abort)> {
        lock(&self.own).clone()
    }

    /// Resolves when the turns so far have ended.
    pub async fn settled(&self) {
        self.turns.settled().await;
    }
}

/// `12/25/2026, 5:20:05 AM`, as the window writes a moment in English.
fn us_date_time(at: i64) -> String {
    let at = jiff::Timestamp::from_millisecond(at)
        .unwrap_or_default()
        .to_zoned(jiff::tz::TimeZone::system());
    at.strftime("%-m/%-d/%Y, %-I:%M:%S %p").to_string()
}

/// The remark for a run that starts more than ten minutes after it was due.
pub fn late(due: i64) -> String {
    let now = time::now_ms();
    if now - due <= 10 * MINUTE {
        return String::new();
    }
    let (due, now) = (us_date_time(due), us_date_time(now));
    format!("\nThis run was due at {due} and started at {now}.")
}

impl Line {
    /// Takes a message of the person. It joins the turn that goes on, else it starts one and this
    /// ends with it.
    pub fn person(
        self: &Arc<Self>,
        mut run: RunCommand,
        mut origin: LinesMessageOrigin,
        context: Option<Vec<LinesContext>>,
    ) -> BoxFuture<'static, Result<()>> {
        let line = self.clone();
        Box::pin(async move {
            // The line says where a message came from itself, so the share travels with the origin.
            let sent = run.voice_share.take();
            if let Some(share) = origin.voice_share.or(sent) {
                origin.voice_share = Some(share);
                origin.input = match share >= VOICE_SHARE_MIN {
                    true => LinesInput::Voice,
                    false => LinesInput::Text,
                };
            }
            let device = origin.device;
            let entry = line.note_message(&run, origin, context.clone())?;
            if run.prompt.trim().is_empty()
                && let Some(context) = context.filter(|context| !context.is_empty())
            {
                let texts: Vec<_> = context.iter().map(attached).collect();
                run.prompt = texts.join("\n\n");
            }
            let activity = line.home.activity(device, true);
            let turn = line.join_or_start(entry, run);
            tokio::try_join!(activity, turn)?;
            Ok(())
        })
    }

    /// Writes the message into the journal, with what the person did since the one before.
    fn note_message(
        &self,
        run: &RunCommand,
        origin: LinesMessageOrigin,
        context: Option<Vec<LinesContext>>,
    ) -> Result<Journal> {
        let actions = match origin.channel {
            Some(_) => None,
            None => {
                let before = {
                    let book = lock(&self.book);
                    let last = book.journal.iter().rev().find(|e| e.origin.is_some());
                    last.and_then(|entry| time::parse_iso(&entry.at))
                };
                // The second of slack keeps the press of Send, reported just after the message, out
                // of the next one.
                let since = before.map_or(0, |at| at + 1000);
                let now = time::now_ms();
                self.home.awareness().block(origin.device, since, now)
            }
        };
        let source = origin.channel.clone();
        let source = source.unwrap_or_else(|| origin.device.as_str().to_owned());
        let mut row = Journal::new(
            LinesJournalKind::Message,
            source,
            "message",
            LinesDecision::Woke,
        );
        row.text = Some(run.prompt.clone());
        row.context = context;
        row.attachments = run.attachments.clone();
        row.channel = origin.channel.clone();
        row.origin = Some(origin);
        row.actions = actions;
        row.background = false;
        let mut book = lock(&self.book);
        book.channels.unread = 0;
        book.entry(row)
    }

    async fn join_or_start(self: &Arc<Self>, entry: Journal, run: RunCommand) -> Result<()> {
        let pool = &self.home.options.pool;
        if lock(&self.book).current.is_some() {
            let started = lock(&self.voice.started).clone();
            started.cancelled().await;
            if pool.busy(&self.session_id) {
                let attachments = run.attachments.filter(|files| !files.is_empty());
                let message = QueueAdd {
                    id: Some(entry.entry.id),
                    text: run.prompt,
                    mode: Some(QueueItemMode::Steer),
                    attachments,
                    contexts: run.contexts,
                    inline_images: run.inline_images,
                    ..QueueAdd::default()
                };
                let sent = pool.send(RoutedCommand {
                    session_id: Some(self.session_id.clone()),
                    command: Command::QueueAdd(Box::new(message)),
                });
                let saved = lock(&self.book).save(&[LedgerKey::Journal, LedgerKey::Channels]);
                tokio::try_join!(sent, saved)?;
                return Ok(());
            }
        }
        self.run(&entry, run, None).await.map(|_| ())
    }

    /// Runs a turn for a row of the journal when the turns before it have ended, and tells how it
    /// ended.
    pub(crate) fn run(
        self: &Arc<Self>,
        entry: &Journal,
        mut run: RunCommand,
        due: Option<i64>,
    ) -> BoxFuture<'static, Result<LinesDecision>> {
        let line = self.clone();
        let (id, background) = (entry.entry.id.clone(), entry.background);
        let work = async move {
            if background && line.paused() {
                if let Some(entry) = lock(&line.book).entry_mut(&id) {
                    entry.owed = None;
                }
                return line
                    .end_row(&id, LinesDecision::Skipped, Some("paused"))
                    .await;
            }
            // The chat refuses a run beside the one it started by itself.
            if let Some((_, ended)) = line.voice.own() {
                Abort::any(&[ended, line.signal.clone()]).cancelled().await;
            }
            line.voice.begin();
            lock(&line.book).current = Some(id.clone());
            if let Some(due) = due {
                run.prompt.push_str(&late(due));
            }
            let ended = line.turn(&id, run).await;
            line.voice.end();
            let own = line.voice.own().map(|(id, _)| id);
            lock(&line.book).current = own;
            let decision = ended.as_ref().map_or(LinesDecision::Failed, |end| *end);
            let failed = decision == LinesDecision::Failed;
            // Cut off by the end of the process: the next one takes the turn up again.
            if failed && line.signal.is_aborted() {
                return ended;
            }
            let erred = ended.is_err() || line.voice.erred.load(Ordering::SeqCst);
            let mut owed = lock(&line.book).entry_mut(&id).and_then(|e| e.owed.take());
            owed = owed.filter(|_| failed && erred).and_then(after_error);
            if let Some(entry) = lock(&line.book).entry_mut(&id) {
                entry.owed = owed;
            }
            let saved = line.end_row(&id, decision, None).await;
            ended.and(saved)
        };
        self.voice
            .turns
            .run("lines.turn", Box::pin(work), &self.signal)
    }

    /// Notes how the turn ended.
    async fn end_row(
        &self,
        id: &str,
        decision: LinesDecision,
        reason: Option<&str>,
    ) -> Result<LinesDecision> {
        let saving = {
            let mut book = lock(&self.book);
            if let Some(entry) = book.entry_mut(id) {
                entry.entry.decision = decision;
                if let Some(reason) = reason {
                    entry.entry.reason = reason.to_owned();
                }
            }
            book.save(&[LedgerKey::Journal, LedgerKey::Channels])
        };
        saving.await?;
        Ok(decision)
    }

    async fn turn(&self, id: &str, run: RunCommand) -> Result<LinesDecision> {
        let saving = lock(&self.book).save(&[LedgerKey::Journal]);
        saving.await?;
        let mut stop = self.execute(id, run.clone()).await?;
        let retry = lock(&self.book).line.fallback_model.is_some()
            && self.voice.provider_failed.load(Ordering::SeqCst)
            && stop == RunStopReason::Error;
        if retry {
            self.voice.fallback.store(true, Ordering::SeqCst);
            stop = self.execute(id, run).await?;
        }
        let erred = stop == RunStopReason::Error;
        self.voice.erred.store(erred, Ordering::SeqCst);
        Ok(self.decide(id, stop))
    }

    /// What became of the turn of a row that stopped for `stop`.
    fn decide(&self, id: &str, stop: RunStopReason) -> LinesDecision {
        let mut book = lock(&self.book);
        let ended = matches!(stop, RunStopReason::End | RunStopReason::Done);
        let Some(entry) = book.entry_mut(id) else {
            return LinesDecision::Silent;
        };
        let first = entry.says.iter().find(|say| say.result.delivered);
        let first = first.map(|say| say.id.clone());
        let decision = match &first {
            Some(_) => LinesDecision::Spoke,
            None if !entry.says.is_empty() => LinesDecision::Held,
            None if ended => LinesDecision::Silent,
            None => LinesDecision::Failed,
        };
        entry.entry.tool_call_id = first;
        decision
    }

    /// The chat started a turn from its queue: a message that missed the turn before it, or the
    /// answer to a question. It gets a row like any turn, so that the line can speak in it.
    pub(crate) fn adopt(&self, queue_id: &str) {
        let mut book = lock(&self.book);
        if book.current.as_deref() == Some(queue_id) {
            return;
        }
        let id = match book.entry_mut(queue_id) {
            Some(row) => row.entry.id.clone(),
            None => {
                // An answer gives no more authority than the turn that asked: it stays background.
                let kind = LinesJournalKind::Message;
                let row = Journal::new(kind, "system", "answer", LinesDecision::Woke);
                match book.entry(row) {
                    Ok(row) => row.entry.id,
                    Err(_) => return,
                }
            }
        };
        *lock(&self.voice.own) = Some((id.clone(), Abort::new()));
        book.current.get_or_insert(id);
        // A message of the person that comes now joins this turn.
        self.voice.has_started();
    }

    /// The turn that the chat started by itself is over.
    pub(crate) fn release(self: &Arc<Self>, stop: RunStopReason) {
        let Some((id, ended)) = lock(&self.voice.own).take() else {
            return;
        };
        let decision = self.decide(&id, stop);
        {
            let mut book = lock(&self.book);
            if book.current.as_ref() == Some(&id) {
                book.current = None;
            }
        }
        ended.cancel();
        let line = self.clone();
        self.background(Box::pin(async move {
            line.end_row(&id, decision, None).await.map(|_| ())
        }));
    }

    async fn execute(&self, id: &str, run: RunCommand) -> Result<RunStopReason> {
        let command = RoutedCommand {
            session_id: Some(self.session_id.clone()),
            command: Command::Run(Box::new(run)),
        };
        let reply = self.home.options.pool.send(command).await?;
        let result = reply
            .into_run()
            .ok_or_else(|| Error::invalid("The turn did not start."))?;
        let spent = result.budget.and_then(|budget| budget.spent.cost_usd);
        if let Some(entry) = lock(&self.book).entry_mut(id) {
            let before = entry.entry.cost_usd.unwrap_or_default();
            entry.entry.cost_usd = Some(before + spent.unwrap_or_default());
            entry.cost_at = Some(time::now_iso());
        }
        Ok(result.stop_reason)
    }
}
