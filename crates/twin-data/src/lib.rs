//! What Twin learns from and where it keeps it: the histories of other agents, this project's
//! settings and the library of cases that every project shares.

mod collect;
mod discovery;
mod episodes;
mod files;
mod formats;
mod library;
mod library_view;
mod memory_databases;
mod memory_sources;
mod merge;
mod project_file;
mod records;
mod revision_loop;
mod session;
mod sources;
mod sqlite;
mod state;
mod taste;
mod walk;

pub use collect::{TrainingMessages, TrainingProgress, collect_training_messages, source_messages};
pub use discovery::discover_source;
pub use episodes::{describe_step, finished_step, is_control_tool, recorded_steps, work_summary};
pub use formats::{assistant_words, user_words};
pub use library::{LibraryChange, TwinLibrary, TwinLibraryContent, twin_home};
pub use library_view::{area_index, folder_name, library_files};
pub use memory_sources::collect_harness_memories;
pub use merge::{
    TwinAdditions, TwinMerged, build_taught_twin_candidate, merge_twin_additions, words_of_entry_at,
};
pub use revision_loop::{RevisionCheck, TwinRevisionLoopGuard};
pub use session::read_session;
pub use sources::{
    ENTRY_LIMIT, FILE_LIMIT, SourceDiscovery, SourceFile, SourceMessage, TWIN_MAX_CANDIDATES,
    TWIN_MAX_PROFILE_ENTRIES, clip_words, source_definitions,
};
pub use state::{TwinState, TwinStateStore, empty_twin_state, idle_training};
pub use taste::{collect_command_code_taste, parse_taste_markdown};
