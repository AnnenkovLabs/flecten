//! Finds the skills of the user, of the project and of the app.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use fl_base::fs::{EntryKind, read_bounded, read_dir_sorted};
use fl_base::paths::canonical_existing_path;
use fl_base::{BoxFuture, paths, strings, task};
use fl_config::SkillSourceId;
use fl_proto::skills::SkillTrust;
use indexmap::IndexMap;

use crate::builtin::builtin_skills;
use crate::schema::{MAX_SKILL_BYTES, Skill, SkillDiagnostic, SkillSource, parse_skill_file};

/// Far above any real collection: it only stops a folder that is not one.
const MAX_SKILLS: usize = 5000;

/// A folder that skills are read from.
#[derive(Debug, Clone, PartialEq)]
pub struct SkillScope {
    pub id: SkillSourceId,
    pub directory: PathBuf,
    pub source: SkillSource,
}

/// The skills that were found and what was wrong on the way.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkillDiscovery {
    pub skills: Vec<Skill>,
    pub diagnostics: Vec<SkillDiagnostic>,
    /// By skill name: when to open it, shown to the agent in place of the description.
    pub moments: Option<HashMap<String, String>>,
}

/// Which folder holds the skills of the project.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum ProjectRoot {
    /// The working folder.
    #[default]
    Cwd,
    /// A chat without a project reads only the user's skills.
    None,
    At(PathBuf),
}

#[derive(Debug, Clone, Default)]
pub struct DiscoverOptions {
    pub project_root: ProjectRoot,
    /// The home folder of the user when absent.
    pub home: Option<PathBuf>,
    /// Every source when absent.
    pub sources: Option<Vec<SkillSourceId>>,
    pub trust: Option<IndexMap<String, SkillTrust>>,
    /// Include the skills of the app, which user and project skills replace.
    pub builtin: bool,
}

/// The folders in order of precedence: a later one replaces the skills of an earlier one.
pub fn skill_scopes(cwd: &Path, home: &Path) -> Vec<SkillScope> {
    use SkillSource::{Project, User};
    [
        (SkillSourceId::UserClaude, home, ".claude", User),
        (SkillSourceId::UserAgents, home, ".agents", User),
        (SkillSourceId::UserFlecten, home, ".flecten", User),
        (SkillSourceId::ProjectClaude, cwd, ".claude", Project),
        (SkillSourceId::ProjectAgents, cwd, ".agents", Project),
        (SkillSourceId::ProjectFlecten, cwd, ".flecten", Project),
    ]
    .into_iter()
    .map(|(id, root, folder, source)| SkillScope {
        id,
        directory: root.join(folder).join("skills"),
        source,
    })
    .collect()
}

fn read_skill(
    directory: &Path,
    source: SkillSource,
    diagnostics: &mut Vec<SkillDiagnostic>,
) -> Option<Skill> {
    let file = directory.join("SKILL.md");
    let location = file.to_string_lossy().into_owned();
    let info = match file.metadata() {
        Ok(info) => info,
        Err(error) => {
            diagnostics.push(SkillDiagnostic::error(&location, error.to_string()));
            return None;
        }
    };
    if !info.is_file() {
        return None;
    }
    if info.len() > MAX_SKILL_BYTES {
        let size = (info.len() + 512) / 1024;
        let message = format!(
            "SKILL.md is {size}KB; limit is {}KB",
            MAX_SKILL_BYTES / 1024
        );
        diagnostics.push(SkillDiagnostic::error(&location, message));
        return None;
    }
    let text = match read_bounded(&file, MAX_SKILL_BYTES) {
        Ok(bytes) => strings::lossy(bytes),
        Err(error) => {
            diagnostics.push(SkillDiagnostic::error(&location, error.message));
            return None;
        }
    };
    let directory = directory.to_string_lossy();
    let parsed = parse_skill_file(&text, &location, &directory, source, SkillTrust::Trusted);
    diagnostics.extend(parsed.diagnostics);
    parsed.skill
}

/// The folders directly in `directory` that may hold skills, links to folders included.
fn folders(directory: &Path) -> fl_base::Result<Vec<PathBuf>> {
    let entries = read_dir_sorted(directory)?.into_iter().filter(|entry| {
        let skipped = entry.name == ".git" || entry.name == "node_modules";
        !skipped && matches!(entry.kind, EntryKind::Dir | EntryKind::Symlink)
    });
    let paths = entries.map(|entry| directory.join(entry.name));
    Ok(paths.filter(|path| path.is_dir()).collect())
}

/// The skill of a folder, or those one level down in a folder that only sorts them. A folder with
/// neither stays, so that the missing `SKILL.md` is told.
fn skill_folders(directory: PathBuf) -> Vec<PathBuf> {
    let has_skill = |path: &PathBuf| path.join("SKILL.md").exists();
    if has_skill(&directory) {
        return vec![directory];
    }
    let mut nested = folders(&directory).unwrap_or_default();
    nested.retain(has_skill);
    if nested.is_empty() {
        vec![directory]
    } else {
        nested
    }
}

/// Whether two paths lead to one file, as when one skills folder links to another.
fn same_file(one: &str, other: &str) -> bool {
    let real = |path: &str| canonical_existing_path(Path::new(path)).ok();
    real(one).is_some_and(|one| real(other) == Some(one))
}

fn discover(cwd: &Path, options: &DiscoverOptions) -> SkillDiscovery {
    let mut diagnostics = Vec::new();
    let mut skills: HashMap<String, Skill> = HashMap::new();
    let root = match &options.project_root {
        ProjectRoot::At(root) => paths::resolve(root),
        ProjectRoot::Cwd | ProjectRoot::None => paths::resolve(cwd),
    };
    let home = options
        .home
        .as_deref()
        .map_or_else(paths::home_dir, paths::resolve);

    if options.builtin {
        for skill in builtin_skills(options.trust.as_ref()) {
            skills.insert(skill.name.clone(), skill);
        }
    }

    for scope in skill_scopes(&root, &home) {
        let skipped =
            options.project_root == ProjectRoot::None && scope.source == SkillSource::Project;
        let disabled = options
            .sources
            .as_ref()
            .is_some_and(|s| !s.contains(&scope.id));
        if skipped || disabled || !scope.directory.is_dir() {
            continue;
        }
        let entries = match folders(&scope.directory) {
            Ok(entries) => entries,
            Err(error) => {
                let source = scope.directory.to_string_lossy();
                diagnostics.push(SkillDiagnostic::warning(&source, error.message));
                continue;
            }
        };
        for directory in entries.into_iter().flat_map(skill_folders) {
            let Some(mut skill) = read_skill(&directory, scope.source, &mut diagnostics) else {
                continue;
            };
            if let Some(trust) = options.trust.as_ref().and_then(|t| t.get(&skill.name)) {
                skill.trust = *trust;
            }
            match skills.get(&skill.name) {
                Some(previous) if same_file(&previous.location, &skill.location) => {}
                Some(previous) => diagnostics.push(SkillDiagnostic::warning(
                    &skill.location,
                    format!("skill \"{}\" overrides {}", skill.name, previous.location),
                )),
                None if skills.len() >= MAX_SKILLS => {
                    let message = format!(
                        "skill catalog is full at {MAX_SKILLS} entries; this skill was ignored"
                    );
                    diagnostics.push(SkillDiagnostic::error(&skill.location, message));
                    continue;
                }
                None => {}
            }
            skills.insert(skill.name.clone(), skill);
        }
    }

    let mut skills: Vec<Skill> = skills.into_values().collect();
    skills.sort_by(|a, b| strings::locale_compare(&a.name, &b.name));
    SkillDiscovery {
        skills,
        diagnostics,
        moments: None,
    }
}

/// The skills a workspace can use.
pub fn discover_skills(cwd: &Path, options: DiscoverOptions) -> BoxFuture<'static, SkillDiscovery> {
    let cwd = cwd.to_owned();
    let work = task::blocking(
        "skill discovery",
        Box::new(move || Ok(discover(&cwd, &options))),
    );
    // Only a panic of the scan ends here; the app then works without skills.
    Box::pin(async move { work.await.unwrap_or_default() })
}
