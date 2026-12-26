//! One move from its journal to its end; after a restart it goes on from the phase written there.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use fl_base::redact::redact;
use fl_base::time::now_iso;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_move::refusal_code;
use fl_proto_services::moves::{MoveErrorCode, MovePhase, MoveState};
use serde_json::Value;

use crate::move_host::{Folder, MoveHost, ask, remove_side};
use crate::move_store::{End, Journal};
use crate::util::lock;

mod close;
mod steps;

mod abandon;

const RETRY_MS: [u64; 6] = [1_000, 2_000, 4_000, 8_000, 15_000, 30_000];
/// Failures in a row while both computers are reachable, long enough to notice a lost one.
const TRIES: u32 = 6;
const FOREVER: u32 = u32::MAX;

fn retry_delay(failures: u32) -> Duration {
    let at = (failures.max(1) as usize).min(RETRY_MS.len()) - 1;
    Duration::from_millis(RETRY_MS[at])
}

pub(crate) struct MoveRun {
    host: Arc<MoveHost>,
    journal: Mutex<Journal>,
    cancel: Abort,
    /// The computer of that end was removed from the list; only that ends talking to it.
    removed_from: Abort,
    removed_to: Abort,
}

impl MoveRun {
    pub(crate) fn new(host: Arc<MoveHost>, journal: Journal) -> Arc<Self> {
        let cancel = Abort::new();
        if journal.taking {
            cancel.cancel();
        }
        let gone: Vec<String> = [&journal.mv.from, &journal.mv.to]
            .into_iter()
            .filter_map(|end| end.location.clone())
            // Removed while this daemon was not running.
            .filter(|location| host.peers.connection(location).is_none())
            .collect();
        let run = Arc::new(Self {
            host,
            journal: Mutex::new(journal),
            cancel,
            removed_from: Abort::new(),
            removed_to: Abort::new(),
        });
        gone.iter().for_each(|location| run.removed(location));
        run
    }

    pub(crate) fn journal(&self) -> MutexGuard<'_, Journal> {
        lock(&self.journal)
    }

    pub(crate) fn active(&self) -> bool {
        matches!(
            self.journal().mv.state,
            MoveState::Moving | MoveState::Unknown
        )
    }

    /// Stops and gives the chat back. Too late once it arrived.
    pub(crate) async fn take_back(&self) -> Result<()> {
        if !self.active() {
            return Ok(());
        }
        let save = {
            let mut journal = self.journal();
            if journal.mv.landed.is_some() {
                return Ok(());
            }
            journal.taking = true;
            self.host.store.save(&journal)
        };
        save.await?;
        self.cancel.cancel();
        Ok(())
    }

    pub(crate) fn removed(&self, location: &str) {
        let (from, to) = {
            let journal = self.journal();
            (
                journal.mv.from.location.as_deref() == Some(location),
                journal.mv.to.location.as_deref() == Some(location),
            )
        };
        if from {
            self.removed_from.cancel();
        }
        if to {
            self.removed_to.cancel();
        }
    }

    pub(crate) fn run(self: Arc<Self>) -> BoxFuture<'static, Result<()>> {
        Box::pin(async move {
            if self.active() {
                self.go().await?;
            }
            if self.journal().owes && !self.host.stop.is_aborted() {
                self.deliver_close().await?;
            }
            Ok(())
        })
    }

    fn live(&self) -> Abort {
        Abort::any(&[
            self.host.stop.clone(),
            self.cancel.clone(),
            self.removed_from.clone(),
            self.removed_to.clone(),
        ])
    }

    /// For talking to one end about what must be finished: taking back does not cut it off.
    fn reach(&self, end: End) -> Abort {
        Abort::any(&[self.host.stop.clone(), self.removed_end(end).clone()])
    }

    fn removed_end(&self, end: End) -> &Abort {
        match end {
            End::From => &self.removed_from,
            End::To => &self.removed_to,
        }
    }

    async fn go(&self) -> Result<()> {
        let result = self.forward().await;
        let Err(error) = result else { return Ok(()) };
        if self.host.stop.is_aborted() {
            return Ok(());
        }
        match self.abandon(error).await {
            Err(failed) if !self.host.stop.is_aborted() => {
                let code = Some(MoveErrorCode::Failed);
                self.end(MoveState::Failed, code, Some(&failed)).await
            }
            _ => Ok(()),
        }
    }

    async fn forward(&self) -> Result<()> {
        let phase = self.journal().mv.phase;
        // Landing is taken back by asking the other side, finishing not at all.
        if phase != MovePhase::Finishing {
            self.live().check()?;
        }
        if self.journal().mv.phase == MovePhase::Packing {
            self.pack().await?;
        }
        if self.journal().mv.phase == MovePhase::Sending {
            self.send().await?;
        }
        if self.journal().mv.phase == MovePhase::Landing {
            self.land(phase == MovePhase::Landing).await?;
        }
        self.finish().await
    }

    async fn enter(&self, phase: MovePhase) -> Result<()> {
        self.journal().mv.phase = phase;
        self.save().await?;
        (self.host.changed)();
        Ok(())
    }

    async fn state(&self, state: MoveState) -> Result<()> {
        if self.journal().mv.state == state {
            return Ok(());
        }
        self.journal().mv.state = state;
        self.save().await?;
        (self.host.changed)();
        Ok(())
    }

    fn save(&self) -> BoxFuture<'static, Result<()>> {
        self.host.store.save(&self.journal())
    }

    fn away(&self, ends: &[End]) -> bool {
        ends.iter().any(|end| {
            let location = self.journal().end(*end).location.clone();
            location.is_some_and(|location| !self.host.online(&location))
        })
    }

    /// Before the next try of a step: a computer that is away is waited for as long as it takes.
    async fn ready(&self, ends: &[End], signal: &Abort) -> Result<()> {
        for end in ends {
            let location = self.journal().end(*end).location.clone();
            if let Some(location) = location {
                let connection = self.host.connection_of(&location)?;
                connection.when_online(signal).await?;
            }
        }
        signal.check()
    }

    /// After a failed try: nothing to try again is the error. Only failures while everything is
    /// reachable are counted.
    async fn failed(
        &self,
        error: Error,
        ends: &[End],
        signal: &Abort,
        failures: &mut u32,
        tries: u32,
    ) -> Result<()> {
        signal.check()?;
        if refusal_code(&error).is_some() {
            return Err(error);
        }
        if self.away(ends) {
            return Ok(());
        }
        *failures = failures.saturating_add(1);
        if *failures >= tries {
            return Err(error);
        }
        signal.sleep(retry_delay(*failures)).await
    }

    fn ask(
        &self,
        end: End,
        command: Value,
        limit: Duration,
        signal: &Abort,
    ) -> BoxFuture<'static, Result<Value>> {
        let (location, cwd, projectless) = {
            let journal = self.journal();
            let at = journal.end(end);
            (at.location.clone(), at.cwd.clone(), journal.scratch(end))
        };
        let Some(cwd) = cwd else {
            let error = Error::internal("The folder there is not known yet.");
            return Box::pin(std::future::ready(Err(error)));
        };
        let folder = Folder { cwd, projectless };
        let peers = self.host.peers.as_ref();
        ask(peers, location.as_deref(), &folder, command, limit, signal)
    }
}
