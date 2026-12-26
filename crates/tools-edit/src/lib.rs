//! The tools that change existing files: `edit` and `apply_patch`.

mod edit;
mod indent;
mod patch;
mod support;

pub use edit::{EditMatches, Match, MatchStrategy, edit_tool, find_edit_matches, mismatch_hint};
pub use patch::{
    Hunk, HunkLine, HunkLineKind, PatchFile, PatchOp, apply_hunks, apply_patch_tool,
    parse_apply_patch,
};
