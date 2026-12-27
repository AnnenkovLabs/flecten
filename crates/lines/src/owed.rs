//! Turns for events that did not end: after a restart or an error of the provider they run again.

use std::sync::Arc;

use fl_atlas::lines::{LedgerKey, MINUTE, Owed, render};
use fl_base::{Result, prompt, time};
use fl_proto_services::lines::LinesDecision;

use crate::line::{Line, internal_run};
use crate::lock;

/// How often a turn is tried again before the event counts as failed.
const TRIES: u32 = 3;

/// 5, 20 and 80 minutes: a provider or a network comes back within them.
fn delay(tries: u32) -> i64 {
    (5 * MINUTE) << (2 * tries)
}

/// What is owed after a turn that ended in an error.
pub(crate) fn after_error(owed: Owed) -> Option<Owed> {
    (owed.tries < TRIES).then(|| Owed {
        at: Some(time::now_ms() + delay(owed.tries)),
        tries: owed.tries + 1,
        ..owed
    })
}

impl Line {
    /// Runs the turns that are owed and due. `restarted` also takes those that the last process
    /// left waiting or half done.
    pub(crate) async fn run_owed(self: &Arc<Self>, now: i64, restarted: bool) -> Result<()> {
        let mut found = Vec::new();
        let left = match restarted {
            true => std::mem::take(&mut *lock(&self.left)),
            false => Vec::new(),
        };
        let saving = {
            let mut book = lock(&self.book);
            for entry in &mut book.journal {
                let Some(owed) = &mut entry.owed else {
                    continue;
                };
                let why = match owed.at {
                    Some(at) if at <= now => "the model could not be reached.",
                    None if left.contains(&entry.entry.id) && owed.tries >= TRIES => {
                        entry.entry.decision = LinesDecision::Failed;
                        entry.owed = None;
                        continue;
                    }
                    None if left.contains(&entry.entry.id) => {
                        owed.tries += 1;
                        "Flecten was closed or restarted."
                    }
                    _ => continue,
                };
                owed.at = None;
                let again = render(&prompt!("lines/again.md"), &[("why", why)]);
                let text = format!("{}\n\n{again}", owed.prompt);
                found.push((entry.clone(), text));
            }
            if found.is_empty() {
                return Ok(());
            }
            book.save(&[LedgerKey::Journal])
        };
        saving.await?;
        for (entry, text) in found {
            let due = time::parse_iso(&entry.entry.at);
            let run = self.run(&entry, internal_run(text), due);
            self.background(Box::pin(async move { run.await.map(|_| ()) }));
        }
        Ok(())
    }
}
