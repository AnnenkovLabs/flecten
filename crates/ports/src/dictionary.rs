//! Words with a meaning of their own in a project.

use fl_base::{BoxFuture, Result};
use fl_proto::dictionary::DictionaryRecord;

/// The dictionary of a project.
pub trait DictionaryPort: Send + Sync {
    fn list(&self) -> BoxFuture<'_, Result<Vec<DictionaryRecord>>>;
}
