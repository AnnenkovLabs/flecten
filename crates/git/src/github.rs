//! GitHub through the `gh` program, with the sign-in the person already has.

mod access;
mod api;
mod check_responses;
mod detail;
mod failure;
mod logs;
mod map;
mod news;
mod open;
mod queries;
mod read;
mod responses;
mod update;
mod write;

pub use access::access;
pub use api::{rest, rest_text};
pub use failure::{FailureKind, failure, failure_kind};
pub use logs::{FailedLogs, failed_logs};
pub use news::{News, NewsItem, NewsKind, Seen, collect_news};
pub use open::{OpenPullOptions, open_pull};
pub use read::{
    PullSnapshot, Workflow, list_pulls, parent_of, pull_of_branch, read_pull, read_pull_snapshot,
};
pub use update::{review, update_pull};
pub use write::{act, check_run_ids};
