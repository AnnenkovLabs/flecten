//! The parts of a session that stand for the crates above it.

use std::path::Path;
use std::sync::{Arc, Mutex};

use fl_base::json::JsonObject;
use fl_base::{Abort, BoxFuture, Result};
use fl_events::hooks::{HookInput, HookName, HookOutcome};
use fl_ports::testing::MemoryReads;
use fl_ports::{DiagnosticItem, DiagnosticSnapshot, FileDiagnostics, HookRunner};
use fl_session::SessionParts;
use serde_json::Value;

use super::{Jobs, agent_loop, lock};

struct NoDiagnostics;

impl FileDiagnostics for NoDiagnostics {
    fn before_write<'a>(
        &'a self,
        _: &'a [std::path::PathBuf],
        _: Abort,
    ) -> BoxFuture<'a, Result<DiagnosticSnapshot>> {
        Box::pin(async { Ok(DiagnosticSnapshot::default()) })
    }

    fn after_write<'a>(
        &'a self,
        _: &'a [std::path::PathBuf],
        _: DiagnosticSnapshot,
        _: Abort,
    ) -> BoxFuture<'a, Result<Vec<DiagnosticItem>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn drain_pending(&self) -> Vec<DiagnosticItem> {
        Vec::new()
    }

    fn warmup(&self, _: &[std::path::PathBuf]) {}

    fn inspect_file<'a>(
        &'a self,
        _: &'a Path,
        _: bool,
        _: Abort,
    ) -> BoxFuture<'a, Result<Option<Vec<DiagnosticItem>>>> {
        Box::pin(async { Ok(None) })
    }

    fn query_lsp<'a>(
        &'a self,
        _: &'a Path,
        _: &'a str,
        _: JsonObject,
        _: Abort,
    ) -> BoxFuture<'a, Result<Value>> {
        Box::pin(async { Ok(Value::Null) })
    }

    fn dispose(&self) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }
}

type AnswerHook = Box<dyn Fn(HookName, &HookInput) -> HookOutcome + Send + Sync>;

/// Answers each hook with a closure and keeps what was asked.
pub struct Hooks {
    pub answer: AnswerHook,
    pub asked: Mutex<Vec<(HookName, HookInput)>>,
}

impl HookRunner for Hooks {
    fn has(&self, _: HookName) -> bool {
        true
    }

    fn run(&self, event: HookName, input: HookInput, _: Abort) -> BoxFuture<'static, HookOutcome> {
        let outcome = (self.answer)(event, &input);
        lock(&self.asked).push((event, input));
        Box::pin(async move { outcome })
    }
}

/// The parts of a session with the small loop.
pub fn parts(jobs: &Arc<Jobs>) -> SessionParts {
    let jobs = jobs.clone();
    SessionParts {
        run_agent: Arc::new(|agent| Box::pin(agent_loop(agent))),
        run_surface_call: Arc::new(|call| {
            Box::pin(async move {
                call.tool
                    .execute(call.call.args, call.context)
                    .await
                    .map(Some)
            })
        }),
        hooks: Arc::new(|_, _| {
            Arc::new(Hooks {
                answer: Box::new(|_, _| HookOutcome::default()),
                asked: Mutex::default(),
            })
        }),
        language: Arc::new(|_| panic!("no chat here is translated")),
        terminals: Arc::new(move |_| jobs.clone()),
        diagnostics: Arc::new(|_| Arc::new(NoDiagnostics)),
        reads: Arc::new(|| Arc::new(MemoryReads::default())),
    }
}
