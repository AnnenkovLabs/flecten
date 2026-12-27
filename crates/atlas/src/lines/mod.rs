//! What Lines keeps and shows: its files, journal, threads, memory and the person's rhythm.

mod attachments;
mod files;
mod ledger;
mod ledger_state;
mod ledger_threads;
mod markdown;
mod memory;
mod memory_prompt;
mod presence;
mod proposals;
mod records;
mod rhythm;
mod rules;
mod source;
mod task_requests;
mod time;

pub use attachments::{PersonMessages, Send, attached, person_messages};
pub use files::{Files, Saving, identifier};
pub use ledger::{Book, Ledger, LedgerKey, Scout};
pub use ledger_threads::{compact, is_open};
pub use markdown::plain_text;
pub use memory::{Lines, Memory, render};
pub use presence::{Activity, Checkins, Presence, Returned, device_words};
pub use proposals::{Proposal, propose, resolve_skill};
pub use records::{Channels, DigestRecord, Journal, Owed, Say, WatchRecord};
pub use rhythm::rhythm_of;
pub use rules::{code_rules, github_standards, is_github_line, line_prompt, with_code_rules};
pub use source::{flecten_source, flecten_source_from};
pub use task_requests::{Delegate, RunMode, TaskDecision, TaskOperation, TaskRequest};
pub use time::{DAY, IDENTIFIER_MAX, MINUTE, local_timestamp};
