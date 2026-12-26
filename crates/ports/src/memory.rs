//! Notes a project keeps between chats.

use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::memory::{
    MemoryReconciliation, MemoryReconciliationResult, MemoryRecord, MemoryWrite,
};
use fl_events::memory_command::MemoryDelivery;
use serde_json::Value;

/// The records of a project.
pub trait MemoryPort: Send + Sync {
    /// All records with the forgotten ones, so that a chat can withdraw what it was told.
    fn list(&self) -> BoxFuture<'_, Result<Vec<MemoryRecord>>>;

    /// Saves a record; fails when `expected_revision` is not the current one.
    fn put(&self, write: MemoryWrite) -> BoxFuture<'_, Result<MemoryRecord>>;

    /// Marks a record as forgotten; fails when the revision is not the current one.
    fn forget<'a>(
        &'a self,
        id: &'a str,
        expected_revision: u64,
    ) -> BoxFuture<'a, Result<MemoryRecord>>;

    /// Saves and forgets in one step.
    fn reconcile(
        &self,
        change: MemoryReconciliation,
    ) -> BoxFuture<'_, Result<MemoryReconciliationResult>>;
}

/// The memory of one run: it knows what the conversation says and which sources it has.
pub trait MemoryRuntime: Send + Sync {
    /// What the model has to hear about memory before its next turn, within a budget of tokens.
    fn refresh(&self, budget_tokens: usize) -> BoxFuture<'_, Option<MemoryDelivery>>;

    /// Takes a waiting notice, as after a failed checkpoint.
    fn take_notice(&self) -> Option<MemoryDelivery>;

    /// Runs the memory tool. Failures are in the result.
    fn execute(&self, args: Value) -> BoxFuture<'_, ToolResult>;

    /// Saves the candidates of the `done` tool. Failures are in the result.
    fn finish(&self, candidates: Value) -> BoxFuture<'_, ToolResult>;
}

/// The memory of a subagent: its assignment carries no authority to change what the project
/// remembers.
pub fn read_only_memory(port: std::sync::Arc<dyn MemoryPort>) -> std::sync::Arc<dyn MemoryPort> {
    std::sync::Arc::new(ReadOnlyMemory(port))
}

struct ReadOnlyMemory(std::sync::Arc<dyn MemoryPort>);

fn refused<T: Send + 'static>() -> BoxFuture<'static, Result<T>> {
    let message = "Child memory is read-only. Return evidence to the parent agent.";
    Box::pin(async move { Err(fl_base::Error::invalid(message)) })
}

impl MemoryPort for ReadOnlyMemory {
    fn list(&self) -> BoxFuture<'_, Result<Vec<MemoryRecord>>> {
        self.0.list()
    }

    fn put(&self, _write: MemoryWrite) -> BoxFuture<'_, Result<MemoryRecord>> {
        refused()
    }

    fn forget<'a>(&'a self, _id: &'a str, _revision: u64) -> BoxFuture<'a, Result<MemoryRecord>> {
        refused()
    }

    fn reconcile(
        &self,
        _change: MemoryReconciliation,
    ) -> BoxFuture<'_, Result<MemoryReconciliationResult>> {
        refused()
    }
}
