//! GitHub as a channel of Lines: one personal App, webhooks on a server, polling elsewhere.

mod alerts;
mod app;
mod args;
mod cards;
mod channel;
mod comments;
mod commit;
mod connect;
mod crypto;
mod deliver;
mod dependencies;
mod events;
mod feeds;
mod git;
mod http;
mod hub;
mod labels;
mod merge;
mod merge_pulls;
mod moves;
mod owner;
mod permissions;
mod poll;
mod progress;
mod publish;
mod read;
mod reports;
mod repository;
mod schemas;
mod store;
mod tool;
mod tool_run;
mod trial;
mod wake;
mod window;
mod write;
mod writing;

use std::sync::{Mutex, MutexGuard, PoisonError};

pub use channel::GitHub;
pub use comments::fix_link;
pub use crypto::{HOOK, KEY, app_jwt, valid_signature};
pub use hub::Bases;
pub use owner::repo_of_remote;
pub use progress::render_block;
pub use wake::{fence, mentions, thread_id};
pub use window::{CommentContext, PullLink};

/// A panic of another holder does not make the data unusable.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
