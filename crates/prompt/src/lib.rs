//! What opens a run: the system prompt and its environment, attachments, slash commands, the look at
//! the workspace before the first turn, and the rules of goals and retries.

pub mod attachments;
pub mod custom;
pub mod git_context;
pub mod goal;
pub mod preflight;
pub mod prompt;
pub mod repo_map;

mod scan;

pub use attachments::{
    AttachmentOptions, LoadedAttachments, load_attachments, with_attachment_blocks,
};
pub use custom::{
    CommandDirectory, CommandScope, CustomCommand, SlashEntry, SlashSkill, SlashSource,
    command_directories, expand_slash_prompt, load_custom_commands, slash_entries,
};
pub use fl_events::media::pdf_header_offset;
pub use git_context::{GitSnapshot, collect_git_snapshot, format_git_snapshot};
pub use preflight::{PreflightBundle, PreflightOptions, build_zero_step_preflight};
pub use prompt::{
    BuildPromptOptions, BuiltPrompt, PromptSection, ResponseFormat, build_prompt,
    configured_budget, prompt_stamp, prompt_version,
};
pub use repo_map::{RepoMapOptions, build_startup_repo_map, startup_repo_map};
