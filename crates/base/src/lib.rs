//! What every crate of the core stands on: errors, cancellation, tasks, files, paths, text and time.

pub mod abort;
pub mod assets;
pub mod encoding;
pub mod env;
pub mod error;
pub mod foreign_git;
pub mod fs;
pub mod git;
pub mod hash;
pub mod js;
pub mod json;
pub mod lines;
pub mod markdown;
pub mod memory;
pub mod paths;
pub mod process;
pub mod redact;
pub mod serializer;
pub mod strings;
pub mod task;
pub mod testing;
pub mod time;
pub mod truncate;
pub mod utf16;
pub mod watch;

pub use abort::{Abort, AbortReason, abortable, abortable_detached};
pub use error::{Code, Error, Result, codes};
/// The boxed future that crosses crate boundaries.
pub use futures_util::future::BoxFuture;
pub use serializer::{KeyedSerializer, Serializer, Turn};
