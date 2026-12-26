//! Chats and sandboxes of the project that were left before they finished.

use std::collections::{HashMap, HashSet};

use fl_base::{Abort, Result, time, utf16};
use fl_events::storage::{
    AttentionAcceptance, SessionAttention, SessionListOptions, SessionSummary,
};
use fl_events::{EventKind, RunStopReason};
use fl_exec::sandbox::{SandboxManager, SandboxManagerOptions};
use fl_ports::{SessionActivity, SessionLogs as _, TimedEvent};
use fl_proto_services::atlas::{AtlasUnfinished, AtlasUnfinishedState};
use fl_store::events::{apply_attention, backfill_attention};

use crate::service::AppService;

const PLACE_MAX: usize = 300;

/// Where the work of a chat stopped, and what it waits for.
fn details(events: Vec<TimedEvent>) -> (String, SessionAttention) {
    let (mut next, mut last) = (String::new(), String::new());
    let mut attention = SessionAttention {
        waiting: false,
        acceptance: None,
    };
    for TimedEvent { event, .. } in events {
        apply_attention(&mut attention, &event);
        let kind = match event.kind {
            EventKind::WorkerEvent { event } => event.kind,
            kind => kind,
        };
        match kind {
            EventKind::ContextCompacted(compacted) => {
                if let Some(summary) = compacted.context_summary {
                    next = summary.fields.next;
                }
            }
            EventKind::MessageFinished(message) => last = message.text,
            _ => {}
        }
    }
    let text = if next.is_empty() { last } else { next };
    let line = text.split('\n').next().unwrap_or_default().trim_end();
    (utf16::head(line, PLACE_MAX).to_owned(), attention)
}

fn state_of(
    session: &SessionSummary,
    live: Option<&SessionActivity>,
    attention: &SessionAttention,
) -> Option<AtlasUnfinishedState> {
    let is_pending = match live {
        Some(live) => {
            let peek = &live.peek;
            let questions = peek
                .state
                .as_ref()
                .and_then(|state| state.questions.as_ref());
            peek.approvals > 0 || questions.is_some_and(|questions| !questions.is_empty())
        }
        None => attention.waiting,
    };
    let is = |flag: Option<bool>| flag == Some(true);
    if is_pending {
        Some(AtlasUnfinishedState::Waiting)
    } else if live.is_some_and(|live| live.peek.running) {
        Some(AtlasUnfinishedState::Running)
    } else if is(session.interrupted) {
        Some(AtlasUnfinishedState::Interrupted)
    } else if is(session.running) {
        Some(AtlasUnfinishedState::Running)
    } else if attention.acceptance == Some(AttentionAcceptance::Accepted) {
        None
    } else if attention.acceptance == Some(AttentionAcceptance::Stopped)
        || session.stop_reason == Some(RunStopReason::Stopped)
    {
        Some(AtlasUnfinishedState::Stopped)
    } else {
        None
    }
}

/// Everything unfinished in the project; nothing without one.
pub(super) async fn unfinished(app: &AppService, signal: &Abort) -> Result<Vec<AtlasUnfinished>> {
    let Some(project) = app.project_root() else {
        return Ok(Vec::new());
    };
    tokio::select! {
        items = read(app, project.to_owned(), signal) => items,
        reason = signal.cancelled() => Err(reason),
    }
}

async fn read(
    app: &AppService,
    project: std::path::PathBuf,
    signal: &Abort,
) -> Result<Vec<AtlasUnfinished>> {
    let manager = SandboxManager::new(SandboxManagerOptions {
        project,
        root: None,
        ports: None,
        trusted: None,
    });
    let mut sandboxes = manager.list().await;
    sandboxes.retain(|view| {
        let has_commits = view
            .status
            .as_ref()
            .is_some_and(|status| status.commits > 0);
        !view.record.applied && has_commits
    });
    let owned: HashSet<&str> = sandboxes
        .iter()
        .filter_map(|view| view.record.owner.session_id.as_deref())
        .collect();
    let activity = app.pool.activity();
    let live: HashMap<&str, &SessionActivity> = activity
        .iter()
        .map(|entry| (entry.session_id.as_str(), entry))
        .collect();
    backfill_attention(app.cwd(), signal).await?;
    let mut items = Vec::new();
    let mut owners = HashMap::new();
    for session in app.saved.list(SessionListOptions::default()).await? {
        let live = live.get(session.id.as_str()).copied();
        // The index already says whether a chat can be listed: only those journals are read.
        let is_known_idle = session
            .attention
            .as_ref()
            .is_some_and(|attention| state_of(&session, live, attention).is_none());
        if is_known_idle && !owned.contains(session.id.as_str()) {
            continue;
        }
        let (place, attention) = details(app.logs().read(&session.id).await?);
        let state = state_of(&session, live, &attention);
        let info = Info {
            title: session.title,
            place,
            updated_at: session.updated_at,
        };
        if let Some(state) = state {
            items.push(info.item(&session.id, state, None));
        }
        owners.insert(session.id, info);
    }
    for view in &sandboxes {
        let record = &view.record;
        let id = record.owner.session_id.as_deref().unwrap_or_default();
        let (state, sandbox) = (AtlasUnfinishedState::Unapplied, Some(record.id.clone()));
        items.push(match owners.get(id) {
            Some(info) => info.item(id, state, sandbox),
            None => Info {
                title: record.owner.label.clone(),
                place: record.branch.clone(),
                updated_at: time::iso(record.created_at),
            }
            .item(id, state, sandbox),
        });
    }
    Ok(items)
}

struct Info {
    title: String,
    place: String,
    updated_at: String,
}

impl Info {
    fn item(
        &self,
        session_id: &str,
        state: AtlasUnfinishedState,
        sandbox_id: Option<String>,
    ) -> AtlasUnfinished {
        AtlasUnfinished {
            session_id: session_id.to_owned(),
            title: self.title.clone(),
            state,
            place: self.place.clone(),
            updated_at: self.updated_at.clone(),
            sandbox_id,
        }
    }
}
