//! The events of a chat as the window opens them.

use std::path::Path;

use fl_base::paths::session_paths;
use fl_base::redact::Redactor;
use fl_base::{BoxFuture, Result, task, time};
use fl_events::Validate;
use fl_events::storage::SessionSummary;
use fl_ports::TimedEvent;

use super::branches::project_branches;
use super::envelope::{is_known, read_journal};
use super::index::{in_turn, mask};
use super::sessions::assert_session_id;

/// The events of the selected branch; empty for an unknown session. An event with fields this
/// version refuses is left out.
pub fn read_session(cwd: &Path, id: &str) -> BoxFuture<'static, Result<Vec<TimedEvent>>> {
    let (cwd, id) = (cwd.to_owned(), id.to_owned());
    task::blocking(
        "session read",
        Box::new(move || {
            assert_session_id(&id)?;
            let envelopes = read_journal(&session_paths(&cwd, &id)?.events)?.envelopes;
            let branch = project_branches(&envelopes)?;
            let selected = branch.take_selected(envelopes).into_iter();
            Ok(selected
                .filter(|envelope| is_known(&envelope.event))
                .filter_map(|mut envelope| {
                    envelope.event.validate("").ok()?;
                    let is_timed = envelope.schema_version > 0;
                    Some(TimedEvent {
                        timestamp: is_timed.then(|| time::parse_iso(&envelope.ts)).flatten(),
                        event: envelope.event,
                    })
                })
                .collect())
        }),
    )
}

/// The entry of one chat as its journal tells it, not the index; nothing without a readable start.
pub fn read_summary(cwd: &Path, id: &str) -> BoxFuture<'static, Result<Option<SessionSummary>>> {
    let id = id.to_owned();
    in_turn(cwd, "session summary", move |index| {
        assert_session_id(&id)?;
        let mut summary = index.scan(&id);
        summary
            .iter_mut()
            .for_each(|summary| mask(summary, &Redactor::new(&[])));
        Ok(summary)
    })
}
