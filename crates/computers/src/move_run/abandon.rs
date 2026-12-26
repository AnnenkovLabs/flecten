//! How a move ends.

use super::*;

impl MoveRun {
    /// The move does not go on: the chat is given back, unless it turns out to have arrived.
    pub(super) async fn abandon(&self, error: Error) -> Result<()> {
        // It arrived, only settling the source did not work out.
        if self.journal().mv.landed.is_some() {
            return self.end(MoveState::Done, None, Some(&error)).await;
        }
        let told = refusal_code(&error)
            .and_then(|code| fl_base::json::from_value::<MoveErrorCode>(Value::from(code)).ok());
        let code = if self.cancel.is_aborted() {
            MoveErrorCode::Closed
        } else if let Some(code) = told {
            code
        } else if self.removed_from.is_aborted()
            || self.removed_to.is_aborted()
            || self.away(&[End::From, End::To])
        {
            MoveErrorCode::Offline
        } else {
            MoveErrorCode::Failed
        };
        let target = &self.removed_to;
        if self.journal().mv.phase == MovePhase::Landing && !target.is_aborted() {
            match self.close().await? {
                Some(Some(landed)) => {
                    self.journal().mv.landed = Some(landed);
                    return self.finish().await;
                }
                None if !target.is_aborted() => self.journal().owes = true,
                _ => {}
            }
        }
        // A folder made over there can only be taken away once that computer is back.
        let made = {
            let journal = self.journal();
            journal.new_folder && journal.mv.to.cwd.is_some()
        };
        if made && !target.is_aborted() && self.away(&[End::To]) {
            self.journal().owes = true;
        }
        self.settle(serde_json::json!({ "outcome": "stayed" }))
            .await?;
        let journal = self.journal().clone();
        remove_side(&self.host, &journal, End::From, true).await;
        // A target that still has to hear about it keeps the package until then.
        if !journal.owes {
            remove_side(&self.host, &journal, End::To, true).await;
        }
        let shown = (!self.cancel.is_aborted()).then_some(&error);
        self.end(MoveState::Failed, Some(code), shown).await
    }

    pub(super) async fn end(
        &self,
        state: MoveState,
        code: Option<MoveErrorCode>,
        error: Option<&Error>,
    ) -> Result<()> {
        {
            let mut journal = self.journal();
            journal.mv.state = state;
            journal.mv.error = code;
            if let Some(error) = error {
                journal.mv.detail = Some(redact(&error.message).into_owned());
            }
            journal.finished_at = Some(now_iso());
        }
        self.save().await?;
        (self.host.changed)();
        (self.host.refresh)();
        Ok(())
    }
}
