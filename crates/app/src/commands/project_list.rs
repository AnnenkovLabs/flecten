//! The folders this computer remembers, with their chats. Nothing else on the disk is looked at.

use std::path::{Path, PathBuf};

use fl_base::json::JsonObject;
use fl_base::paths::{read_project_index, same_project_path};
use fl_base::{BoxFuture, Error, Result, task};
use fl_config::{has_data_directory, migrate_data_directory};
use fl_events::storage::{SessionListOptions, SessionSummary};
use fl_git::git::repository_of;
use fl_ports::{SavedProjects, with_linked_projects};
use fl_proto_services::lines::LINES_HOME_DIR;
use fl_session_host::LineOrigins;
use fl_store::events::list_sessions;
use futures_util::future::join_all;
use serde_json::{Value, json};

use crate::ports::server_link::ServerLink;
use crate::profile::{SCRATCH_DIR, profile};
use crate::service::AppService;

const GONE: &str = "Select the folder again to restore access.";

async fn saved_sessions(root: PathBuf) -> Result<Vec<SessionSummary>> {
    let folder = root.clone();
    let prepare = move || {
        let has_data = has_data_directory(&folder)?;
        if has_data {
            migrate_data_directory(&folder)?;
        }
        Ok(has_data)
    };
    if !task::blocking("data folder", Box::new(prepare)).await? {
        return Ok(Vec::new());
    }
    list_sessions(&root, SessionListOptions::default()).await
}

fn object(value: Value) -> JsonObject {
    match value {
        Value::Object(fields) => fields,
        _ => JsonObject::new(),
    }
}

/// The remembered folders of a profile. The last entry is the one for chats without a project.
struct FolderList<'a> {
    profile: Option<PathBuf>,
    /// The open project, which knows more of its chats than the disk.
    current: Option<&'a AppService>,
    lines: bool,
}

impl FolderList<'_> {
    fn roots(&self) -> Result<Vec<JsonObject>> {
        let Some(profile) = &self.profile else {
            return Ok(Vec::new());
        };
        let home = profile.join(LINES_HOME_DIR);
        let mut roots = Vec::new();
        if self.lines {
            roots.push(object(json!({
                "path": home,
                "projectRoot": home,
                "name": "Lines",
                "lines": true,
                "trust": "trusted",
            })));
        }
        for project in read_project_index(profile)?.projects {
            if project.path == home {
                continue;
            }
            let mut entry = object(serde_json::to_value(&project)?);
            entry.insert("projectRoot".into(), json!(project.path));
            roots.push(entry);
        }
        Ok(roots)
    }

    async fn sessions(&self, root: &Path) -> Result<Vec<SessionSummary>> {
        match self.current {
            Some(app) if same_project_path(root, app.cwd()) => {
                app.saved.list(SessionListOptions::default()).await
            }
            _ => saved_sessions(root.to_owned()).await,
        }
    }

    async fn details(&self, root: &Path) -> Result<JsonObject> {
        match tokio::fs::metadata(root).await {
            Ok(found) if found.is_dir() => {}
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            _ => return Err(Error::invalid(GONE)),
        }
        let (sessions, repository) = tokio::join!(self.sessions(root), repository_of(root));
        let (sessions, folder) = (sessions?, root.to_owned());
        let list = move || Ok(json!(LineOrigins::of_process().list(&folder, sessions)));
        let sessions = task::blocking("line origins", Box::new(list)).await?;
        Ok(object(
            json!({ "repository": repository, "sessions": sessions }),
        ))
    }

    async fn entry(&self, mut project: JsonObject) -> JsonObject {
        let root = project.get("path").and_then(Value::as_str);
        let root = PathBuf::from(root.unwrap_or_default());
        let details = self.details(&root).await;
        project.extend(
            details.unwrap_or_else(|error| {
                object(json!({ "sessions": [], "error": error.to_string() }))
            }),
        );
        project
    }

    /// The folder for chats without a project; the open one when it is that.
    async fn scratch(&self) -> Result<JsonObject> {
        let own = self
            .current
            .filter(|app| app.project_root().is_none() && app.lines.is_none());
        let folder = match (&self.profile, self.current) {
            (Some(profile), _) => profile.join(SCRATCH_DIR),
            (None, Some(app)) => app.cwd().to_owned(),
            (None, None) => PathBuf::new(),
        };
        let sessions = match (own, &self.profile) {
            (Some(app), _) => app.saved.list(SessionListOptions::default()).await?,
            (None, Some(_)) => saved_sessions(folder.clone()).await?,
            (None, None) => Vec::new(),
        };
        Ok(object(json!({
            "path": folder,
            "projectRoot": null,
            "name": "",
            "trust": "trusted",
            "sessions": sessions,
        })))
    }

    async fn read(&self) -> Result<Vec<JsonObject>> {
        let projects = self.roots()?.into_iter().map(|project| self.entry(project));
        let (mut projects, scratch) = tokio::join!(join_all(projects), self.scratch());
        projects.push(scratch?);
        Ok(projects)
    }
}

/// The projects of this computer and those of the linked server.
pub(super) async fn project_list(app: &AppService) -> Result<Vec<JsonObject>> {
    let linked = ServerLink::of_process().linked_projects().await;
    let list = FolderList {
        profile: profile(),
        current: Some(app),
        lines: linked.is_none()
            && app
                .config()
                .lines
                .as_ref()
                .is_none_or(|lines| lines.enabled),
    };
    Ok(with_linked_projects(list.read().await?, linked))
}

/// What a profile remembers, for a process without an open project.
pub struct ProfileProjects(pub PathBuf);

impl SavedProjects for ProfileProjects {
    fn list(&self, lines: bool) -> BoxFuture<'static, Result<Vec<JsonObject>>> {
        let profile = Some(self.0.clone());
        Box::pin(async move {
            let list = FolderList {
                profile,
                current: None,
                lines,
            };
            list.read().await
        })
    }
}

#[cfg(test)]
mod tests {
    use fl_base::paths::add_project;
    use fl_base::testing::temp_dir;

    use super::*;

    #[tokio::test]
    async fn listing_folders_that_were_never_opened_leaves_them_as_they_are() {
        let (profile, project) = (temp_dir(), temp_dir());
        add_project(&profile, &project).unwrap();
        let listed = ProfileProjects(profile.to_path_buf())
            .list(false)
            .await
            .unwrap();
        let paths: Vec<&str> = listed
            .iter()
            .filter_map(|entry| entry["path"].as_str())
            .collect();
        let scratch = profile.join(SCRATCH_DIR);
        assert_eq!(
            paths,
            [project.to_str().unwrap(), scratch.to_str().unwrap()]
        );
        assert!(
            listed
                .iter()
                .all(|entry| entry["sessions"] == serde_json::json!([]))
        );
        assert_eq!(std::fs::read_dir(&*project).unwrap().count(), 0);
        assert!(!scratch.exists());
    }

    #[tokio::test]
    async fn a_repository_without_an_origin_is_listed_as_null() {
        let (profile, project) = (temp_dir(), temp_dir());
        let made = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&*project)
            .status()
            .unwrap();
        assert!(made.success());
        add_project(&profile, &project).unwrap();
        let listed = ProfileProjects(profile.to_path_buf())
            .list(false)
            .await
            .unwrap();
        assert_eq!(listed[0].get("repository"), Some(&Value::Null));
    }

    #[tokio::test]
    async fn a_folder_that_is_gone_says_how_to_get_it_back() {
        let (profile, project) = (temp_dir(), temp_dir());
        add_project(&profile, &project).unwrap();
        std::fs::remove_dir_all(&*project).unwrap();
        let listed = ProfileProjects(profile.to_path_buf())
            .list(false)
            .await
            .unwrap();
        assert!(
            listed[0]["error"]
                .as_str()
                .unwrap()
                .contains("Select the folder again")
        );
    }
}
