//! Project instructions: the AGENTS.md and CLAUDE.md files a session starts with.

mod conflicts;
mod discovery;
mod frontmatter;
mod locations;
mod read;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use fl_base::paths::canonical_path;
use fl_base::{BoxFuture, Result, task};

pub use conflicts::InstructionConflict;
pub use frontmatter::{ParsedRuleFile, parse_rule_frontmatter};
pub use locations::{InstructionLocations, default_instruction_locations};

use read::Budget;

const DEFAULT_NESTED_DEPTH: usize = 3;
const DEFAULT_NESTED_FILES: usize = 32;

/// Where a file of instructions comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstructionKind {
    Managed,
    User,
    Project,
    Local,
    Nested,
}

impl InstructionKind {
    /// The name in the heading of the source.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Managed => "managed",
            Self::User => "user",
            Self::Project => "project",
            Self::Local => "local",
            Self::Nested => "nested",
        }
    }
}

/// One loaded file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstructionSource {
    pub kind: InstructionKind,
    pub path: PathBuf,
    pub text: String,
}

/// Everything loaded, the text for the prompt and headings that disagree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstructionBundle {
    pub sources: Vec<InstructionSource>,
    pub text: String,
    pub conflicts: Vec<InstructionConflict>,
}

/// Loads the instructions of a session in `cwd`; `locations` overrides the default places.
pub fn load_instructions(
    cwd: &Path,
    locations: InstructionLocations,
) -> BoxFuture<'static, Result<InstructionBundle>> {
    let cwd = cwd.to_owned();
    task::blocking(
        "load instructions",
        Box::new(move || Ok(load(&cwd, &locations))),
    )
}

fn read_sources(
    kind: InstructionKind,
    paths: &[PathBuf],
    seen: &mut HashSet<PathBuf>,
    budget: &mut Budget,
    sources: &mut Vec<InstructionSource>,
) {
    for candidate in paths {
        let Ok(path) = canonical_path(candidate) else {
            continue;
        };
        if seen.contains(&path) {
            continue;
        }
        let Some(raw) = read::read_text_file(&path, budget, kind != InstructionKind::Nested) else {
            continue;
        };
        seen.insert(path.clone());
        let text = read::expand_imports(&path, raw, seen, budget);
        sources.push(InstructionSource { kind, path, text });
    }
}

/// Rules without a path scope load at the start; scoped ones come with the files they name.
fn read_project_rules(
    cwd: &Path,
    seen: &mut HashSet<PathBuf>,
    budget: &mut Budget,
    sources: &mut Vec<InstructionSource>,
) {
    for folder in [".flecten", ".claude"] {
        let folder = cwd.join(folder).join("rules");
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.ends_with(".md"))
            .collect();
        names.sort();
        for name in names {
            let Ok(path) = canonical_path(&folder.join(name)) else {
                continue;
            };
            if seen.contains(&path) {
                continue;
            }
            let Some(raw) = read::read_text_file(&path, budget, true) else {
                continue;
            };
            let parsed = parse_rule_frontmatter(&raw);
            if !parsed.paths.is_empty() || parsed.body.is_empty() {
                continue;
            }
            seen.insert(path.clone());
            sources.push(InstructionSource {
                kind: InstructionKind::Project,
                path,
                text: parsed.body,
            });
        }
    }
}

fn render(sources: &[InstructionSource]) -> String {
    let block = |source: &InstructionSource| {
        let scope = match source.path.parent() {
            Some(parent) if source.kind == InstructionKind::Nested => {
                format!("\nApplies to files under: {}", parent.display())
            }
            _ => String::new(),
        };
        format!(
            "## {} instructions\n\nSource: {}{scope}\n\n{}",
            source.kind.as_str(),
            source.path.display(),
            source.text
        )
    };
    sources.iter().map(block).collect::<Vec<_>>().join("\n\n")
}

fn load(cwd: &Path, locations: &InstructionLocations) -> InstructionBundle {
    use InstructionKind as Kind;
    let defaults = default_instruction_locations(cwd);
    let mut seen = HashSet::new();
    let mut sources = Vec::new();
    let mut budget = Budget::default();

    for (kind, own, default) in [
        (Kind::Managed, &locations.managed, &defaults.managed),
        (Kind::User, &locations.user, &defaults.user),
        (Kind::Project, &locations.project, &defaults.project),
        (Kind::Local, &locations.local, &defaults.local),
    ] {
        if let Some(paths) = own.as_ref().or(default.as_ref()) {
            read_sources(kind, paths, &mut seen, &mut budget, &mut sources);
        }
    }
    if locations.project.is_none() {
        read_project_rules(cwd, &mut seen, &mut budget, &mut sources);
    }

    if locations.nested.or(defaults.nested) == Some(true) {
        let depth = locations.nested_max_depth.unwrap_or(DEFAULT_NESTED_DEPTH);
        let files = locations.nested_max_files.unwrap_or(DEFAULT_NESTED_FILES);
        let found = discovery::discover_nested_instructions(
            cwd,
            depth.min(16),
            files.min(DEFAULT_NESTED_FILES),
        );
        budget.limited |= found.limited;
        read_sources(
            Kind::Nested,
            &found.paths,
            &mut seen,
            &mut budget,
            &mut sources,
        );
    }

    let mut blocks = vec![render(&sources)];
    if locations.nested != Some(false) {
        blocks.push(fl_base::prompt!("project-instruction-discovery.md", trim).into_owned());
    }
    if budget.limited {
        blocks.push(fl_base::prompt!("project-instruction-limit.md", trim).into_owned());
    }
    blocks.retain(|block| !block.is_empty());
    InstructionBundle {
        text: blocks.join("\n\n"),
        conflicts: conflicts::conflicts_of(&sources),
        sources,
    }
}
