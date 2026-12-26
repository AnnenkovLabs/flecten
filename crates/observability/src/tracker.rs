//! The runs in progress and the counters that describe them when they end.

use std::collections::HashSet;

use fl_base::hash::uuid;
use fl_config::HarnessConfig;
use fl_events::event::{Event, EventKind};
use indexmap::IndexMap;

use crate::TelemetryEmit;
use crate::recorder::Recorder;
use crate::sanitize::{normalize_model, normalize_provider};

const MAX_ALIASES: usize = 200;

#[derive(Debug, Clone)]
pub(crate) struct ActiveTool {
    pub(crate) tool: String,
    pub(crate) started_at: f64,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ActiveRun {
    pub(crate) session_id: String,
    pub(crate) parent_session_id: Option<String>,
    pub(crate) run_session_id: String,
    pub(crate) role: &'static str,
    pub(crate) started_at: f64,
    pub(crate) first_token_at: Option<f64>,
    pub(crate) provider: String,
    pub(crate) protocol: String,
    pub(crate) model: String,
    pub(crate) reasoning: String,
    pub(crate) turns: u64,
    pub(crate) tool_calls: u64,
    pub(crate) tool_failures: u64,
    pub(crate) tool_calls_repaired: u64,
    pub(crate) tool_calls_retried: u64,
    pub(crate) active_tools: IndexMap<String, ActiveTool>,
    pub(crate) compactions: u64,
    pub(crate) compaction_failures: u64,
    pub(crate) retries: u64,
    pub(crate) fallbacks: u64,
    pub(crate) provider_turns: u64,
    pub(crate) provider_turns_failed: u64,
    pub(crate) provider_invalid_frames: u64,
    pub(crate) provider_empty_responses: u64,
    pub(crate) message_resets: u64,
    pub(crate) hooks_executed: u64,
    pub(crate) hooks_failed: u64,
    pub(crate) hooks_blocked: u64,
    pub(crate) translations: u64,
    pub(crate) translation_failures: u64,
    pub(crate) last_retry_kind: Option<String>,
    pub(crate) last_response_outcome: Option<String>,
    pub(crate) approvals_requested: u64,
    pub(crate) approvals_denied: u64,
    pub(crate) subagents: u64,
    pub(crate) has_html_summary: bool,
    pub(crate) graceful_stopped: bool,
    pub(crate) force_stopped: bool,
    pub(crate) phase: &'static str,
}

/// What the process did so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrackerTotals {
    pub runs_started: u64,
    pub runs_completed: u64,
    pub tool_calls: u64,
    pub errors: u64,
}

/// The run an event belongs to, as far as properties go.
pub(crate) struct Origin {
    pub(crate) run_session_id: String,
    pub(crate) role: &'static str,
    pub(crate) provider: String,
    pub(crate) protocol: String,
    pub(crate) model: String,
}

/// Where an event came from: the chat itself, its Worker or one of its subagents.
#[derive(Clone, Copy)]
pub(crate) struct Source<'a> {
    pub(crate) forced_role: Option<&'static str>,
    pub(crate) parent: Option<&'a str>,
    pub(crate) subagent_id: Option<&'a str>,
}

/// Follows session events and turns them into product events.
pub struct TelemetryTracker {
    pub(crate) active_runs: IndexMap<String, ActiveRun>,
    pub(crate) manual_compactions: HashSet<String>,
    pub(crate) totals: TrackerTotals,
    aliases: IndexMap<String, String>,
    pub(crate) approvals: IndexMap<String, (f64, String, String)>,
    pub(crate) subagents: IndexMap<String, f64>,
    pub(crate) recorder: Recorder,
    clock: Box<dyn Fn() -> f64 + Send + Sync>,
}

impl TelemetryTracker {
    /// `clock` counts milliseconds and never goes back.
    pub fn new(clock: Box<dyn Fn() -> f64 + Send + Sync>) -> Self {
        Self {
            active_runs: IndexMap::new(),
            manual_compactions: HashSet::new(),
            totals: TrackerTotals::default(),
            aliases: IndexMap::new(),
            approvals: IndexMap::new(),
            subagents: IndexMap::new(),
            recorder: Recorder::default(),
            clock,
        }
    }

    pub fn totals(&self) -> TrackerTotals {
        self.totals
    }

    pub(crate) fn now(&self) -> f64 {
        (self.clock)()
    }

    /// The name under which the runs of a session are reported instead of its id.
    pub fn alias_of(&mut self, session_id: &str) -> String {
        if let Some(existing) = self.aliases.get(session_id) {
            return existing.clone();
        }
        if self.aliases.len() >= MAX_ALIASES {
            self.aliases.shift_remove_index(0);
        }
        let created = format!("rs_{}", &uuid()[..12]);
        self.aliases.insert(session_id.to_owned(), created.clone());
        created
    }

    /// Keys of the runs a command for `session` reaches; all of them when none is of the session.
    pub(crate) fn find_runs(&self, session: Option<&str>, to_worker: bool) -> Vec<String> {
        let of_session = |run: &ActiveRun| {
            session.is_none_or(|id| {
                run.session_id == id || run.parent_session_id.as_deref() == Some(id)
            })
        };
        let mut pool: Vec<_> = self
            .active_runs
            .iter()
            .filter(|(_, run)| of_session(run))
            .collect();
        if pool.is_empty() {
            pool = self.active_runs.iter().collect();
        }
        if to_worker && pool.iter().any(|(_, run)| run.role == "worker") {
            pool.retain(|(_, run)| run.role == "worker");
        }
        pool.into_iter().map(|(key, _)| key.clone()).collect()
    }

    pub(crate) fn find_tool(&self, call_id: &str) -> Option<(&ActiveRun, &ActiveTool)> {
        self.active_runs
            .values()
            .find_map(|run| Some((run, run.active_tools.get(call_id)?)))
    }

    /// Follows one event of a session, unwrapping those of its Worker and subagents.
    pub fn handle_event(
        &mut self,
        event: &Event,
        emit: &mut TelemetryEmit<'_>,
        config: &HarnessConfig,
    ) {
        let parent = Some(event.session_id.as_str()).filter(|id| !id.is_empty());
        let (leaf, source) = match &event.kind {
            EventKind::WorkerEvent { event } => (
                event.as_ref(),
                Source {
                    forced_role: Some("worker"),
                    parent,
                    subagent_id: None,
                },
            ),
            EventKind::SubagentEvent { id, event } => (
                event.as_ref(),
                Source {
                    forced_role: Some("subagent"),
                    parent,
                    subagent_id: Some(id),
                },
            ),
            _ => (
                event,
                Source {
                    forced_role: None,
                    parent: None,
                    subagent_id: None,
                },
            ),
        };
        self.handle_leaf(leaf, source, emit, config);
    }

    pub(crate) fn run_key(&self, session: &str, source: Source<'_>) -> Option<String> {
        let key = |id: &str, role: &str| format!("{id}:{role}");
        let found = |key: String| self.active_runs.contains_key(&key).then_some(key);
        if let Some(subagent) = source.subagent_id {
            return found(key(subagent, "subagent"));
        }
        if session.is_empty() {
            return None;
        }
        match source.forced_role {
            Some(role) => found(key(session, role)),
            None => ["talker", "single", "worker", "subagent"]
                .into_iter()
                .find_map(|role| found(key(session, role))),
        }
    }

    pub(crate) fn origin(
        &mut self,
        session: &str,
        run: Option<&str>,
        source: Source<'_>,
        config: &HarnessConfig,
    ) -> Origin {
        if let Some(run) = run.and_then(|key| self.active_runs.get(key)) {
            return Origin {
                run_session_id: run.run_session_id.clone(),
                role: run.role,
                provider: run.provider.clone(),
                protocol: run.protocol.clone(),
                model: run.model.clone(),
            };
        }
        let session = Some(session).filter(|id| !id.is_empty());
        Origin {
            run_session_id: self.alias_of(source.parent.or(session).unwrap_or("global")),
            role: source.forced_role.unwrap_or("single"),
            provider: normalize_provider(&config.provider).to_owned(),
            protocol: protocol_of(config, &config.provider),
            model: normalize_model(&config.provider, &config.model),
        }
    }
}

/// The wire dialect of a configured provider, `unknown` for another one.
pub(crate) fn protocol_of(config: &HarnessConfig, provider: &str) -> String {
    let protocol = config.providers.get(provider).map(|entry| entry.protocol);
    protocol
        .and_then(|protocol| serde_json::to_value(protocol).ok())
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_else(|| "unknown".to_owned())
}
