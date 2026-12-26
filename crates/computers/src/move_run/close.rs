//! Telling both ends how a move ended.

use fl_base::redact::redact;
use fl_base::{Error, Result};
use fl_move::refusal_code;
use fl_proto_services::moves::MoveLanded;
use serde_json::{Value, json};

use super::steps::{LAND, maybe_landed};
use super::{FOREVER, MoveRun, retry_delay};
use crate::move_host::{ASK, remove_side};
use crate::move_store::End;

const CLOSE_TRIES: u32 = 3;

impl MoveRun {
    /// Tells the source how the move ended, however often it takes: only its removal ends that.
    pub(super) async fn settle(&self, how: Value) -> Result<()> {
        let (session, id) = {
            let journal = self.journal();
            (journal.mv.session_id.clone(), journal.mv.id.clone())
        };
        let mut command = json!({ "type": "chat.move.settle", "sessionId": session, "moveId": id });
        if let (Some(command), Value::Object(how)) = (command.as_object_mut(), how) {
            command.extend(how);
        }
        let told = self.until_told(End::From, command).await;
        match told {
            Err(error) if !self.removed_from.is_aborted() => Err(error),
            _ => Ok(()),
        }
    }

    async fn until_told(&self, end: End, command: Value) -> Result<()> {
        let signal = self.reach(end);
        let mut failures = 0;
        loop {
            self.ready(&[end], &signal).await?;
            // The chat takes no message until this is heard: a refusal is asked again as well.
            let told = self.ask(end, command.clone(), ASK, &signal).await;
            match told {
                Ok(_) => return Ok(()),
                Err(_) => {
                    let error = Error::internal("The source did not settle the move.");
                    self.failed(error, &[end], &signal, &mut failures, FOREVER)
                        .await?;
                }
            }
        }
    }

    fn close_query(&self) -> Value {
        let id = self.journal().mv.id.clone();
        json!({ "type": "chat.move.landed", "moveId": id, "close": true })
    }

    /// Closes the id at the target. The outer option is empty when it cannot be asked now.
    pub(super) async fn close(&self) -> Result<Option<Option<MoveLanded>>> {
        let command = self.close_query();
        let signal = self.reach(End::To);
        for attempt in 1..=CLOSE_TRIES {
            if self.away(&[End::To]) {
                break;
            }
            let reply = self.ask(End::To, command.clone(), LAND, &signal).await;
            match reply.and_then(maybe_landed) {
                Ok(landed) => return Ok(Some(landed)),
                Err(error) => {
                    if self.host.stop.is_aborted() {
                        return Err(error);
                    }
                    if signal.is_aborted() {
                        break;
                    }
                    self.host.stop.sleep(retry_delay(attempt)).await?;
                }
            }
        }
        Ok(None)
    }

    /// The move ended while the target was away. Now it is told, however late.
    pub(super) async fn deliver_close(&self) -> Result<()> {
        if let Err(error) = self.close_late().await {
            if self.host.stop.is_aborted() {
                return Ok(());
            }
            if !self.removed_to.is_aborted() {
                self.journal().mv.detail = Some(redact(&error.message).into_owned());
            }
        }
        self.journal().owes = false;
        self.save().await?;
        (self.host.changed)();
        Ok(())
    }

    async fn close_late(&self) -> Result<()> {
        let signal = self.reach(End::To);
        let ends = [End::To];
        let query = self.close_query();
        let mut failures = 0;
        let landed = loop {
            self.ready(&ends, &signal).await?;
            let reply = self.ask(End::To, query.clone(), LAND, &signal).await;
            match reply.and_then(maybe_landed) {
                Ok(landed) => break landed,
                Err(error) => {
                    self.failed(error, &ends, &signal, &mut failures, FOREVER)
                        .await?;
                }
            }
        };
        if landed.is_some() {
            // The copy there is the older one: it stays, marked as gone towards the source.
            let command = {
                let journal = self.journal();
                let from = &journal.mv.from;
                json!({
                    "type": "chat.move.settle",
                    "sessionId": journal.mv.session_id,
                    "moveId": journal.mv.id,
                    "outcome": "left",
                    "to": { "location": from.location, "name": from.name, "cwd": from.cwd },
                })
            };
            let mut failures = 0;
            loop {
                self.ready(&ends, &signal).await?;
                match self.ask(End::To, command.clone(), ASK, &signal).await {
                    Ok(_) => break,
                    Err(mut error) => {
                        // Someone works in that copy right now: asked again until it is idle.
                        if refusal_code(&error) == Some("busy") {
                            error = Error::internal(error.message);
                        }
                        self.failed(error, &ends, &signal, &mut failures, FOREVER)
                            .await?;
                    }
                }
            }
            self.journal().mv.detail =
                Some("It had arrived after all. The copy there is marked as moved away.".into());
        }
        let journal = self.journal().clone();
        remove_side(&self.host, &journal, End::To, landed.is_none()).await;
        Ok(())
    }
}
