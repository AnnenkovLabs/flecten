//! Packing, sending, landing and finishing.

use std::time::Duration;

use fl_base::{Error, Result};
use fl_move::{move_error, refusal_code};
use fl_ports::SANDBOX_WAIT;
use fl_proto_services::moves::{MoveErrorCode, MoveLanded, MoveManifest, MovePhase, MoveState};
use serde_json::{Value, json};

use super::{MoveRun, TRIES};
use crate::move_files::{Side, transfer};
use crate::move_host::{ASK, make_target, package, remove_side, room_there};
use crate::move_store::End;

const STEP: Duration = Duration::from_secs(10 * 60);
/// A landing may set up a sandbox there, and `landed` waits behind it: the runtime answers first.
pub(super) const LAND: Duration = SANDBOX_WAIT.saturating_add(Duration::from_secs(60));

fn strings(value: &Value, most: usize) -> Result<Vec<String>> {
    let list: Vec<String> = fl_base::json::from_value(value.clone())?;
    if list.len() > most {
        return Err(Error::invalid("The list is too long."));
    }
    Ok(list)
}

/// `{ "landed": ... }`, where null says it did not arrive.
pub(super) fn maybe_landed(mut reply: Value) -> Result<Option<MoveLanded>> {
    let Some(landed) = reply.get_mut("landed") else {
        return Err(Error::invalid("The reply says nothing about the landing."));
    };
    match landed.take() {
        Value::Null => Ok(None),
        landed => Ok(Some(MoveLanded::parse(landed)?)),
    }
}

impl MoveRun {
    pub(super) async fn pack(&self) -> Result<()> {
        let signal = self.live();
        let ends = [End::From, End::To];
        let mut failures = 0;
        loop {
            self.ready(&ends, &signal).await?;
            match self.pack_once().await {
                Ok(()) => break,
                Err(error) => {
                    self.failed(error, &ends, &signal, &mut failures, TRIES)
                        .await?;
                }
            }
        }
        signal.check()?;
        if self.journal().mv.from.cwd.is_none() {
            return Err(Error::internal("The move has no source."));
        }
        self.enter(MovePhase::Sending).await
    }

    async fn pack_once(&self) -> Result<()> {
        let signal = self.live();
        let journal = self.journal().clone();
        if journal.mv.to.cwd.is_none() {
            let cwd = make_target(&self.host, &journal, &signal).await?;
            self.journal().mv.to.cwd = Some(cwd);
            self.save().await?;
        }
        let session = journal.mv.session_id.clone();
        let mut known = Vec::new();
        if !journal.new_folder {
            let command = json!({ "type": "chat.move.commits", "sessionId": session });
            let reply = self.ask(End::From, command, ASK, &signal).await?;
            let commits = strings(&reply["commits"], 4000)?;
            let query = json!({ "type": "chat.move.known", "commits": commits });
            let reply = self.ask(End::To, query, ASK, &signal).await?;
            known = strings(&reply["known"], 200)?;
        }
        let to = &journal.mv.to;
        let command = json!({
            "type": "chat.move.pack",
            "sessionId": session,
            "moveId": journal.mv.id,
            "known": known,
            // As the computer of the chat knows the target: null is the computer of this daemon.
            "to": { "location": to.location, "name": to.name },
            "include": journal.include,
        });
        // Not cut off by taking back: the chat is given back only after packing is over.
        let stop = self.reach(End::From);
        let mut reply = self.ask(End::From, command, STEP, &stop).await?;
        let manifest = MoveManifest::parse(reply["manifest"].take())?;
        let mut journal = self.journal();
        journal.mv.title.clone_from(&manifest.title);
        journal.mv.total = manifest.files.iter().map(|file| file.bytes).sum();
        journal.manifest = Some(manifest);
        Ok(())
    }

    fn side(&self, location: Option<&str>, id: &str) -> Result<Side> {
        Ok(match location {
            None => Side::Local(package(&self.host, id)?),
            Some(location) => Side::Peer(self.host.connection_of(location)?, id.to_owned()),
        })
    }

    pub(super) async fn send(&self) -> Result<()> {
        let journal = self.journal().clone();
        let Some(manifest) = &journal.manifest else {
            return Err(Error::internal("The move has no package."));
        };
        let signal = self.live();
        let ends = [End::From, End::To];
        let id = journal.mv.id.clone();
        let progress = |bytes| {
            self.journal().mv.bytes = bytes;
            (self.host.changed)();
        };
        let mut failures = 0;
        loop {
            self.ready(&ends, &signal).await?;
            let sent = async {
                let journal = self.journal().clone();
                if !room_there(&self.host, &journal, &signal).await? {
                    let code = MoveErrorCode::NoSpace;
                    return Err(move_error(code, "Not enough free space there."));
                }
                let from = self.side(journal.mv.from.location.as_deref(), &id)?;
                let to = self.side(journal.mv.to.location.as_deref(), &id)?;
                transfer(&manifest.files, from, to, &signal, &progress).await
            };
            match sent.await {
                Ok(()) => break,
                Err(error) => {
                    self.failed(error, &ends, &signal, &mut failures, TRIES)
                        .await?;
                }
            }
        }
        self.enter(MovePhase::Landing).await
    }

    /// `asked`: the command may have arrived before, so the other side is asked first.
    pub(super) async fn land(&self, asked: bool) -> Result<()> {
        let signal = self.live();
        let ends = [End::To];
        let mut sent = asked;
        if self.away(&ends) {
            self.state(MoveState::Unknown).await?;
        }
        let mut failures = 0;
        let landed = loop {
            self.ready(&ends, &signal).await?;
            let step = async {
                self.state(MoveState::Moving).await?;
                match self.land_once(&mut sent).await {
                    Err(error) if refusal_code(&error).is_none() && self.away(&ends) => {
                        self.state(MoveState::Unknown).await?;
                        Err(error)
                    }
                    result => result,
                }
            };
            match step.await {
                Ok(landed) => break landed,
                Err(error) => {
                    self.failed(error, &ends, &signal, &mut failures, TRIES)
                        .await?;
                }
            }
        };
        self.journal().mv.landed = Some(landed);
        Ok(())
    }

    async fn land_once(&self, sent: &mut bool) -> Result<MoveLanded> {
        let signal = self.live();
        let (id, manifest) = {
            let journal = self.journal();
            (journal.mv.id.clone(), journal.manifest.clone())
        };
        if *sent {
            let query = json!({ "type": "chat.move.landed", "moveId": id });
            let reply = self.ask(End::To, query, LAND, &signal).await?;
            if let Some(landed) = maybe_landed(reply)? {
                return Ok(landed);
            }
        }
        *sent = true;
        let command = json!({ "type": "chat.move.land", "manifest": manifest });
        let reply = self.ask(End::To, command, LAND, &signal).await?;
        maybe_landed(reply)?.ok_or_else(|| Error::internal("The chat did not arrive."))
    }

    pub(super) async fn finish(&self) -> Result<()> {
        let peer = {
            let mut journal = self.journal();
            let Some(landed) = &journal.mv.landed else {
                return Err(Error::internal("The chat did not arrive."));
            };
            let to = &journal.mv.to;
            let peer = json!({ "location": to.location, "name": to.name, "cwd": landed.cwd });
            journal.mv.state = MoveState::Moving;
            journal.taking = false;
            peer
        };
        self.enter(MovePhase::Finishing).await?;
        self.settle(json!({ "outcome": "left", "to": peer }))
            .await?;
        let journal = self.journal().clone();
        remove_side(&self.host, &journal, End::From, false).await;
        remove_side(&self.host, &journal, End::To, false).await;
        self.end(MoveState::Done, None, None).await
    }
}
