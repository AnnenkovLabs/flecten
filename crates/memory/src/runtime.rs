//! The memory of one run. The port is shared; sources and visibility belong to the session.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::BoxFuture;
use fl_events::ToolResult;
use fl_events::memory_command::{MemoryDelivery, MemoryLevel};
use fl_ports::MemoryPort;
use serde_json::Value;

use crate::History;
use crate::delivery::memory_delivery;
use crate::withdraw::stale_memory_references;

/// Whether the session may read or write memory without asking.
pub type MemoryGate = Arc<dyn Fn() -> BoxFuture<'static, bool> + Send + Sync>;

/// What one run's memory works with.
pub struct MemoryRuntimeOptions {
    pub port: Arc<dyn MemoryPort>,
    /// Without a gate the access is allowed.
    pub automatic_read: Option<MemoryGate>,
    pub automatic_write: Option<MemoryGate>,
    pub session_id: String,
    pub system: String,
    pub messages: History,
    pub secrets: Vec<String>,
}

#[derive(Default)]
struct State {
    failure: Option<String>,
    notice: Option<String>,
}

/// One run's capability to recall and save. Clones share it.
#[derive(Clone)]
pub struct MemoryRuntime {
    pub(crate) options: Arc<MemoryRuntimeOptions>,
    state: Arc<Mutex<State>>,
}

impl MemoryRuntime {
    pub fn new(options: MemoryRuntimeOptions) -> Self {
        Self {
            options: Arc::new(options),
            state: Arc::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn set_notice(&self, notice: String) {
        self.state().notice = Some(notice);
    }

    fn notice(&self) -> Option<MemoryDelivery> {
        let text = self.state().notice.take()?;
        Some(MemoryDelivery {
            text,
            references: Vec::new(),
        })
    }

    async fn delivery(&self, budget: usize) -> Option<MemoryDelivery> {
        let options = &self.options;
        if let Some(gate) = &options.automatic_read
            && !gate().await
        {
            return self.notice();
        }
        let records = match options.port.list().await {
            Ok(records) => records,
            Err(error) => return self.unavailable(&error.message),
        };
        self.state().failure = None;
        let messages = (options.messages)();
        let deliver = |budget| {
            memory_delivery(
                &records,
                &messages,
                &options.session_id,
                &options.system,
                budget,
            )
        };
        let mut withdrawn = stale_memory_references(&records, &messages);
        if withdrawn.is_empty() {
            let delivery = deliver(budget);
            let Some(mut notice) = self.notice() else {
                return delivery;
            };
            let delivery = delivery.unwrap_or_default();
            notice.text = format!("{}\n\n{}", notice.text, delivery.text);
            notice.references = delivery.references;
            return Some(notice);
        }
        let current = if budget > 160 {
            deliver(budget - 100)
        } else {
            None
        };
        let unlisted: Vec<String> = withdrawn
            .iter()
            .filter(|reference| {
                !current.iter().flat_map(|c| &c.references).any(|mentioned| {
                    mentioned.level == MemoryLevel::Invalidated && mentioned.id == reference.id
                })
            })
            .map(|reference| format!("{} (revision {})", reference.id, reference.revision))
            .collect();
        let mut text = "# Project memory update\n\nEarlier saved-memory deliveries were superseded, expired or forgotten and have been withdrawn from this context. Disregard their old versions and any conclusions relying on them. Use memory for current records.".to_owned();
        if !unlisted.is_empty() {
            text += &format!("\n\nInvalidated records: {}.", unlisted.join(", "));
        }
        if let Some(current) = current {
            text += &format!("\n\n{}", current.text);
            withdrawn.extend(current.references);
        }
        Some(MemoryDelivery {
            text,
            references: withdrawn,
        })
    }

    /// Says once that memory is gone, until it works again.
    fn unavailable(&self, message: &str) -> Option<MemoryDelivery> {
        let notice = self.notice();
        let mut state = self.state();
        if state.failure.as_deref() == Some(message) {
            return notice;
        }
        state.failure = Some(message.to_owned());
        let before = notice
            .map(|notice| format!("{}\n\n", notice.text))
            .unwrap_or_default();
        Some(MemoryDelivery {
            text: format!(
                "{before}Project memory is unavailable: {message}. Do not claim to have recalled or saved records."
            ),
            references: Vec::new(),
        })
    }
}

impl fl_ports::MemoryRuntime for MemoryRuntime {
    fn refresh(&self, budget_tokens: usize) -> BoxFuture<'_, Option<MemoryDelivery>> {
        Box::pin(self.delivery(budget_tokens))
    }

    fn take_notice(&self) -> Option<MemoryDelivery> {
        self.notice()
    }

    fn execute(&self, args: Value) -> BoxFuture<'_, ToolResult> {
        Box::pin(self.run(args))
    }

    fn finish(&self, candidates: Value) -> BoxFuture<'_, ToolResult> {
        Box::pin(self.save_finished(candidates))
    }
}
