//! Project memory and the pages that take the place of old conversation.

mod catalog;
mod checkpoint;
mod delivery;
mod execute;
mod pages;
mod read;
mod render;
mod runtime;
mod sources;
mod withdraw;

use std::sync::Arc;

use fl_events::Message;

pub use delivery::{DEFAULT_DELIVERY_TOKENS, memory_delivery, visible_memory};
pub use pages::archive::archive_transcript;
pub use pages::continuation::{continuation_page, render_continuation};
pub use pages::deterministic::{deterministic_page, original_request};
pub use pages::receipts::SummaryReceipts;
pub use pages::render::{PAGE_HEADER, PageRender, Pointers, page_context_message, render_page};
pub use pages::report::{InlineReport, ReportOp, completed_page_report};
pub use pages::runtime::PageRuntime;
pub use pages::summary::{PageField, parse_page_summary, strip_json_fence};
pub use pages::transcript::{page_transcript, split_summary_chunks};
pub use pages::writer::{PageWriter, PageWriterOptions, WrittenPage, summary_output_tokens};
pub use read::read_memories;
pub use render::{memory_active, memory_body, memory_index};
pub use runtime::{MemoryGate, MemoryRuntime, MemoryRuntimeOptions};
pub use sources::{memory_digest, memory_sources, safe_memory_text, validate_evidence};
pub use withdraw::stale_memory_references;

/// The messages of a conversation as they are at this moment.
pub type History = Arc<dyn Fn() -> Arc<Vec<Message>> + Send + Sync>;
