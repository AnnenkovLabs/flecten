//! Agent Skills: finding them, loading their text, the `skill` tool and its limits, the background
//! choice of skills for a task, and the cards that describe them.

mod activation;
mod builtin;
mod card_job;
mod card_writer;
mod cards;
mod catalog;
mod conversation;
mod delivery;
mod discover;
mod frontmatter;
mod handoff;
mod inference;
mod load;
mod notice;
mod policy;
mod replay;
mod resources;
mod schema;
mod scout;
mod selector;
mod service;
mod tool;
mod tool_run;

pub use activation::{
    CachedActivation, SkillActivationData, SkillActivations, delivered_activation,
};
pub use builtin::{BUILTIN_SKILL_NAMES, builtin_skills, read_builtin_skill_file};
pub use card_writer::write_skill_card;
pub use cards::{CardTarget, CardsDeps, SkillCards, skill_moments};
pub use catalog::{SkillCommand, fit_skill_catalog, list_skill_commands, render_skill_catalog};
pub use delivery::{ReadySkill, RenderedDelivery, delivery_reference, render_skill_delivery};
pub use discover::{
    DiscoverOptions, ProjectRoot, SkillDiscovery, SkillScope, discover_skills, skill_scopes,
};
pub use inference::{SkillModel, SkillQuestion, ask_for_json};
pub use load::{LoadedSkill, load_skill, skill_message, skill_text_revision};
pub use policy::{SkillAuthorize, SkillList, skill_tool_policy};
pub use replay::replay_skill_activations;
pub use resources::{
    MAX_SKILL_RESOURCES, SkillResource, list_skill_resources, list_skill_resources_for,
    read_skill_resource,
};
pub use schema::{
    DiagnosticLevel, MAX_SKILL_BYTES, ParsedSkill, Skill, SkillDiagnostic, SkillSource,
    parse_allowed_tools, parse_skill_file,
};
pub use scout::{ConversationEntry, ScoutSituation, SkillPick, Speaker, scout_skills};
pub use selector::{ScoutDeps, SkillScout};
pub use service::{SkillAccess, SkillService, SkillServicePorts};
pub use tool::{SkillFinder, create_skill_tool};

pub use fl_proto::skills::SkillTrust;
