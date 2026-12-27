//! What tasks of a line may touch.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use fl_atlas::lines::flecten_source;
use fl_base::paths::{home_dir, read_project_index};
use fl_config::HarnessConfig;
use fl_events::approval::{
    PermissionAction, PermissionDecision, PermissionPolicy, PermissionRequest, PermissionRule,
};
use fl_observability::configured_access_mode;
use fl_policy::{
    CriticalPathInput, CriticalPaths, LinesRefusal, Platform, ProjectRoots, critical_paths,
};
use fl_ports::LinesPolicy;
use fl_proto::access_mode::ActiveAccessMode;
use fl_session_host::LineOrigins;

use crate::profile::profile;

const MAX_PROJECTS: usize = 64;
/// Every tool call of a line asks for the projects.
const FRESH: Duration = Duration::from_secs(1);

/// The saved projects. A failed read keeps the last list; with none ever read it fails, so the
/// call is refused and not left unprotected.
fn saved_projects(profile: Option<PathBuf>) -> ProjectRoots {
    let last: Mutex<Option<(Instant, Vec<String>)>> = Mutex::default();
    Arc::new(move || {
        let Some(profile) = &profile else {
            return Ok(Vec::new());
        };
        let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, paths)) = last.as_ref()
            && at.elapsed() <= FRESH
        {
            return Ok(paths.clone());
        }
        let paths = match read_project_index(profile) {
            Ok(index) => index
                .projects
                .iter()
                .take(MAX_PROJECTS)
                .map(|project| project.path.to_string_lossy().into_owned())
                .collect(),
            Err(error) => last.take().map(|(_, paths)| paths).ok_or(error)?,
        };
        *last = Some((Instant::now(), paths.clone()));
        Ok(paths)
    })
}

/// Tasks of lines may work in any folder except the critical places of this system. Nothing opens
/// those: not an approval, a mode, a saved grant or an argument. A project that confirms every
/// step, or denies external paths, keeps its rules apart from the closed places.
pub(crate) struct ProjectLinesPolicy {
    cwd: PathBuf,
    /// The home of Lines runs only lines.
    is_lines: bool,
    origins: Arc<LineOrigins>,
    paths: CriticalPaths,
    projects: ProjectRoots,
    refusal: LinesRefusal,
    rules: Vec<PermissionRule>,
}

impl ProjectLinesPolicy {
    pub fn new(
        cwd: &Path,
        config: &HarnessConfig,
        is_lines: bool,
        origins: Arc<LineOrigins>,
    ) -> Self {
        let home = home_dir();
        let profile = profile();
        let paths = critical_paths(&CriticalPathInput {
            platform: Platform::current(),
            home: &home.to_string_lossy(),
            env: &|name| std::env::var(name).ok(),
            profile: profile
                .as_ref()
                .map(|path| path.to_string_lossy())
                .as_deref(),
        });
        let projects = saved_projects(profile);
        // Its own source is open to reading in every access mode; nothing here opens a write.
        let source = is_lines.then(flecten_source).flatten();
        Self {
            cwd: cwd.to_owned(),
            is_lines,
            origins,
            refusal: LinesRefusal::new(&paths, projects.clone()),
            paths,
            projects,
            rules: extra_rules(config, source.as_deref()),
        }
    }
}

fn extra_rules(config: &HarnessConfig, source: Option<&Path>) -> Vec<PermissionRule> {
    let mode = configured_access_mode(config);
    let is_open = matches!(mode, ActiveAccessMode::Agent | ActiveAccessMode::Full)
        && config.permissions.external_path != PermissionPolicy::Deny;
    let allow = || PermissionRule::new(PermissionAction::ExternalPath, PermissionPolicy::Allow);
    let mut rules = Vec::new();
    if is_open {
        rules.push(allow());
    }
    if let Some(source) = source {
        rules.extend(
            ["read", "media_read", "grep", "glob"].map(|tool| PermissionRule {
                tool: Some(tool.to_owned()),
                path_prefix: Some(source.to_string_lossy().into_owned()),
                ..allow()
            }),
        );
    }
    rules
}

impl LinesPolicy for ProjectLinesPolicy {
    fn owns(&self, session_id: Option<&str>) -> bool {
        self.is_lines || self.origins.owns(&self.cwd, session_id)
    }

    fn rules(&self) -> Vec<PermissionRule> {
        self.rules.clone()
    }

    fn closed(&self) -> Vec<String> {
        self.paths.closed.clone()
    }

    fn read_only(&self) -> Vec<String> {
        self.paths.read_only.clone()
    }

    fn writable(&self) -> Vec<String> {
        self.paths.writable.clone()
    }

    fn projects(&self) -> Vec<String> {
        // An unreadable list refuses every path of a line in `refuse`.
        (self.projects)().unwrap_or_default()
    }

    fn refuse(&self, request: &PermissionRequest, path: &Path) -> Option<PermissionDecision> {
        self.refusal.refuse(request, path)
    }
}

#[cfg(test)]
mod tests {
    use fl_base::testing::temp_dir;
    use fl_proto::access_mode::{AccessMode, access_preset};
    use serde_json::json;

    use super::*;

    fn opened(mode: AccessMode) -> Vec<PermissionRule> {
        let preset = access_preset(mode, cfg!(windows));
        let permissions = serde_json::to_value(preset.permissions).unwrap();
        let sandbox = serde_json::to_value(preset.sandbox).unwrap();
        let config = json!({ "permissions": permissions, "sandbox": sandbox });
        extra_rules(&fl_config::parse_config(config).unwrap(), None)
    }

    #[test]
    fn only_a_project_that_confirms_keeps_asking_for_folders() {
        for mode in [AccessMode::Agent, AccessMode::Full] {
            let rules = opened(mode);
            assert_eq!((rules.len(), rules[0].policy), (1, PermissionPolicy::Allow));
            assert_eq!(rules[0].action, PermissionAction::ExternalPath);
        }
        assert!(opened(AccessMode::Confirm).is_empty());

        // The source of the app itself can be read in every project.
        let deny = json!({ "permissions": { "externalPath": "deny" } });
        let source = Path::new("/opt/flecten");
        let rules = extra_rules(&fl_config::parse_config(deny).unwrap(), Some(source));
        let tools: Vec<_> = rules
            .iter()
            .map(|rule| rule.tool.as_deref().unwrap())
            .collect();
        assert_eq!(tools, ["read", "media_read", "grep", "glob"]);
        assert!(
            rules
                .iter()
                .all(|rule| rule.path_prefix.as_deref() == source.to_str())
        );
    }

    #[test]
    fn an_unreadable_list_of_projects_keeps_the_last_one() {
        let profile = temp_dir();
        let index = profile.join("projects.json");
        let project = profile.join("project");
        std::fs::create_dir(&project).unwrap();
        let known = json!({ "version": 1, "projects": [{ "path": project, "name": "p", "trust": "trusted" }] });
        std::fs::write(&index, known.to_string()).unwrap();
        let read = saved_projects(Some(profile.to_path_buf()));
        let paths = read().unwrap();
        assert_eq!(paths, [project.to_string_lossy()]);
        std::fs::write(&index, "{").unwrap();
        std::thread::sleep(FRESH + Duration::from_millis(50));
        assert_eq!(read().unwrap(), paths);
        assert!(saved_projects(Some(profile.to_path_buf()))().is_err());
    }
}
