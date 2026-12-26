//! Brings back what a session knew from its journal: history, active skills and approvals.

use std::path::Path;
use std::sync::Arc;

use fl_base::{Result, codes};
use fl_events::storage::EventEnvelope;
use fl_events::{Event, EventKind, Message};
use fl_ports::{PermissionEngine, SessionLogs};
use fl_proto::session_state::{ApprovalChoice, ApprovalResolver};
use fl_store::attachments::restore_session_media;
use fl_store::events::{project_branches, replay_messages};
use indexmap::IndexSet;

/// Replaces the active skills of a session by those its events tell of. Gets the notices and the
/// results of the `skill` tool on the selected branch, in order.
pub type ReplaySkills = Arc<dyn Fn(&str, &[Event]) + Send + Sync>;

/// The conversation as the model gets it, from the same events as the skills and the approvals
/// that the user gave for the session.
pub async fn session_model_history(
    cwd: &Path,
    session_id: &str,
    logs: &dyn SessionLogs,
    replay_skills: &ReplaySkills,
    permissions: Option<&dyn PermissionEngine>,
) -> Result<Vec<Message>> {
    let envelopes = match logs.envelopes(session_id).await {
        Err(error) if error.code == codes::NOT_FOUND => return Ok(Vec::new()),
        read => read?,
    };
    if let Some(permissions) = permissions {
        restore_grants(session_id, &envelopes, permissions);
    }
    let workers: IndexSet<String> = envelopes
        .iter()
        .filter_map(|envelope| match &envelope.event.kind {
            EventKind::WorkerEvent { event } => event.session().map(str::to_owned),
            _ => None,
        })
        .collect();
    let selected = project_branches(&envelopes)?.take_selected(envelopes);
    for worker in workers {
        let events = selected
            .iter()
            .filter_map(|envelope| match &envelope.event.kind {
                EventKind::WorkerEvent { event } if event.session_id == worker => Some(&**event),
                _ => None,
            });
        replay_skills(&worker, &skill_events(events));
    }
    replay_skills(
        session_id,
        &skill_events(selected.iter().map(|envelope| &envelope.event)),
    );
    let replayed = replay_messages(selected.into_iter().map(Into::into).collect());
    restore_session_media(cwd, session_id, replayed.messages).await
}

/// Approvals hold on every branch: an edit of a message does not take them back.
fn restore_grants(
    session_id: &str,
    envelopes: &[EventEnvelope],
    permissions: &dyn PermissionEngine,
) {
    for envelope in envelopes {
        let event = match &envelope.event.kind {
            EventKind::WorkerEvent { event } => event,
            _ => &envelope.event,
        };
        if let EventKind::ApprovalResolved {
            by: ApprovalResolver::User,
            choice: ApprovalChoice::AllowSession,
            session_grant: Some(grant),
            ..
        } = &event.kind
        {
            permissions.restore_session_grant(grant, session_id);
        }
    }
}

fn skill_events<'a>(events: impl Iterator<Item = &'a Event>) -> Vec<Event> {
    let about_skills = events.filter(|event| match &event.kind {
        EventKind::NoticeApplied(notice) => notice.skill_references.is_some(),
        EventKind::ToolFinished { call, .. } => call.name == "skill",
        _ => false,
    });
    about_skills.cloned().collect()
}
