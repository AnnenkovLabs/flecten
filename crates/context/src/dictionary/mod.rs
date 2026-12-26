//! Terms with agreed meanings: matching, the block the model reads and the public set.

mod catalog;
mod matcher;
mod public;
mod render;
mod runtime;

pub use matcher::{DictionaryMatch, match_dictionary};
pub use public::{DICTIONARY_PUBLIC_SOURCE, DictionaryFetch, PublicDictionary};
pub use render::render_dictionary_match;
pub use runtime::{DictionaryRuntime, memory_allowed, session_dictionary};
