//! What a project keeps on disk: journals of sessions and their list, attachments, pages, the queue,
//! memory, cards of skills, the lock and the trust of the project, and moving older storage over.

pub mod attachments;
pub mod events;
pub mod memory;
pub mod pages;
pub mod project_lock;
pub mod project_trust;
pub mod queue;
pub mod skill_cards;
pub mod storage_migration;

mod concurrent;
mod session_scratch;
