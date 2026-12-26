//! The run of a tool, its output on the way, and the calls it makes itself.

use std::sync::{Arc, Mutex, PoisonError};

use fl_base::{BoxFuture, hash};
use fl_events::{EventKind, ToolCall, ToolResult};
use fl_ports::{
    EventSink, NestedTools, OutputChannel, OutputGuard, PreparedCall, Tool, ToolContext,
    ToolProgress,
};
use fl_proto::image_generation::ImageProgress;
use serde_json::Value;

use super::{ToolExecution, execute_calls};
use crate::path_locks::PathMutexPool;
use crate::results::failed;

/// Runs a call that passed every check.
pub(super) async fn run(
    execution: &ToolExecution,
    prepared: PreparedCall,
    mut context: ToolContext,
) -> ToolResult {
    let id = prepared.call.id.clone();
    let protection = context.provider_protection.as_ref();
    let progress = Arc::new(CallProgress {
        call_id: id.clone(),
        emit: execution.emit.clone(),
        guard: protection.map(|protection| Mutex::new(protection.output_guard())),
    });
    context.progress = Some(progress.clone());
    context.tools = Some(Arc::new(CallTools {
        execution: execution.clone(),
        call_id: id,
        locks: Arc::default(),
    }));
    let result = execution.tools.run(prepared, context).await;
    progress.finish();
    result
}

/// Shows the output of a call. Behind a protected provider it comes at the end, because a secret
/// can be split between two pieces.
struct CallProgress {
    call_id: String,
    emit: EventSink,
    guard: Option<Mutex<Box<dyn OutputGuard>>>,
}

impl CallProgress {
    fn show(&self, text: String, image: Option<ImageProgress>) {
        (self.emit)(EventKind::ToolOutput {
            call_id: self.call_id.clone(),
            text,
            image: image.map(Box::new),
        });
    }

    fn finish(&self) {
        let Some(guard) = &self.guard else {
            return;
        };
        let text = guard
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .finish();
        if !text.is_empty() {
            self.show(text, None);
        }
    }
}

impl ToolProgress for CallProgress {
    fn output(&self, text: &str) {
        match &self.guard {
            Some(guard) => guard
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(text, OutputChannel::Stdout),
            None => self.show(text.to_owned(), None),
        }
    }

    fn image(&self, image: ImageProgress) {
        self.show(String::new(), Some(image));
    }

    // The registry watches the time of a call; nothing is shown here.
    fn alive(&self) {}
}

/// The tools of the session for one call.
struct CallTools {
    execution: ToolExecution,
    call_id: String,
    /// The outer call holds its own lock, so the calls inside it have locks of their own.
    locks: Arc<PathMutexPool>,
}

impl NestedTools for CallTools {
    fn resolve(&self, name: &str) -> Option<Arc<dyn Tool>> {
        let tools = &self.execution.tools;
        let tool = tools.get(&tools.canonical_name(name))?;
        (!tools.unloaded(&tool.spec().name)).then_some(tool)
    }

    fn names(&self) -> Vec<String> {
        let specs = self.execution.tools.specs();
        specs.into_iter().map(|spec| spec.name).collect()
    }

    fn invoke(
        &self,
        tool: Arc<dyn Tool>,
        args: Value,
        mut context: ToolContext,
    ) -> BoxFuture<'static, ToolResult> {
        let call = ToolCall {
            id: format!("{}-{}", self.call_id, hash::uuid()),
            name: tool.spec().name.clone(),
            args,
            extra_content: None,
        };
        let outer = self.execution.tools.clone();
        let tools = (self.execution.nested)(
            vec![tool],
            context.limits,
            Arc::new(move |name, context| {
                outer.get(name).and_then(|_| outer.authorize(name, context))
            }),
        );
        let (emit, call_id) = (self.execution.emit.clone(), self.call_id.clone());
        let progress = context.progress.take();
        context.context_pages = None;
        let execution = ToolExecution {
            tools,
            context,
            parallel_tools: false,
            speculative: None,
            locks: Some(self.locks.clone()),
            emit: Arc::new(move |event| {
                // Whatever a call inside does shows that the outer one is alive.
                if let Some(progress) = &progress {
                    progress.alive();
                }
                match event {
                    EventKind::ToolOutput { text, image, .. } => emit(EventKind::ToolOutput {
                        call_id: call_id.clone(),
                        text,
                        image,
                    }),
                    EventKind::HookFinished { .. } => emit(event),
                    _ => {}
                }
            }),
            ..self.execution.clone()
        };
        Box::pin(async move {
            let batch = execute_calls(vec![call], execution).await;
            let finished = batch.results.into_iter().next();
            finished.map_or_else(
                || failed("Nested tool did not run"),
                |finished| finished.result,
            )
        })
    }
}
