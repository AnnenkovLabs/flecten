//! Carries a chat, its files and its history to another computer. At any moment exactly one copy of
//! the chat can take a turn.

mod apply;
mod apply_code;
mod arrive;
mod chat;
mod code;
mod error;
mod fetch;
mod folder;
mod folder_state;
mod git;
mod handlers;
mod inputs;
mod inspect;
mod journal;
mod land;
mod lfs;
mod look;
mod lookups;
mod mark;
mod pack;
mod pack_repo;
mod plan;
mod prompt;
mod receipt;
mod returned;
mod settle;
mod snapshot;
mod undo;

pub use apply_code::{AppliedCode, ApplyCode, apply_code};
pub use chat::{pack_chat_bundle, unpack_chat_bundle};
pub use code::{
    LandCode, LandedCode, PackCode, commits_of, drop_commit, keep_commit, land_code, pack_code,
    unland_code,
};
pub use error::{LIST_CHANGES, move_error, refusal_code};
pub use folder::{STATE_FOLDERS, bare, folder_record, moves_dir, new_folder, remember_folder};
pub use folder_state::{Folder, find_repo, head};
pub use handlers::{MOVE_COMMANDS, move_commands};
pub use land::{BeforeChat, LandHost, land_package, landed_move};
pub use mark::{Mark, MarkKept, Renamed, assert_stays, mark_path, read_mark, write_mark};
pub use pack::{PackInput, Packed, build_package, known_commits, refs_of};
pub use prompt::{MOVED_SECTION_ID, moved_section};
pub use settle::{SettleHost, SettleInput, SettleOutcome, settle_move};
