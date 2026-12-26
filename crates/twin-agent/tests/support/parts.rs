//! What a session is built from, with the real loop.

use std::path::Path;
use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::ToolResult;
use fl_loop::{LoopParts, LoopRun, run_agent};
use fl_ports::testing::MemoryReads;
use fl_ports::{DiagnosticItem, DiagnosticSnapshot, FileDiagnostics};
use fl_session::{AgentRun, SessionParts};
use serde_json::Value;

/// Sessions with the real loop.
pub fn parts() -> SessionParts {
    SessionParts {
        run_agent: Arc::new(|run: AgentRun| {
            run_agent(LoopRun {
                prompt: run.prompt,
                options: run.options,
                goal: Some(run.goal),
                retry: Some(run.retry),
                parts: LoopParts {
                    model_stream: Arc::new(|provider, request, signal, _, on_rate_limit| {
                        provider.stream(request, signal, on_rate_limit)
                    }),
                    nested: fl_tools_session::registry_maker(),
                },
            })
        }),
        run_surface_call: Arc::new(|_| Box::pin(async { Ok(None::<ToolResult>) })),
        hooks: Arc::new(|_, _| unreachable!("no hooks are configured")),
        language: Arc::new(|_| unreachable!("translation is off")),
        terminals: Arc::new(|_| {
            Arc::new(fl_exec::TerminalManager::new(
                fl_exec::default_terminal_settings(),
            ))
        }),
        diagnostics: Arc::new(|_| Arc::new(NoDiagnostics)),
        reads: Arc::new(|| Arc::new(MemoryReads::default())),
    }
}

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
        _: fl_base::json::JsonObject,
        _: Abort,
    ) -> BoxFuture<'a, Result<Value>> {
        Box::pin(async { Err(Error::internal("There are no code servers here.")) })
    }

    fn dispose(&self) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }
}
