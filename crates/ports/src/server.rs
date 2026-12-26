//! The server this computer is linked to.

use fl_base::BoxFuture;
use fl_base::json::JsonObject;

/// Folders of the linked server.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LinkedProjects {
    pub online: bool,
    /// Entries of its `projects.list`; the last known ones while it is offline.
    pub projects: Vec<JsonObject>,
}

/// The projects of the server, for the list of this computer.
pub trait ServerProjects: Send + Sync {
    /// Asks the server, or gives what it said last. `None` without a link.
    fn list(&self) -> BoxFuture<'static, Option<LinkedProjects>>;
}

/// The folders this computer remembers, as `projects.list` answers them; the last one is the
/// scratch folder. The server's folders are not in it.
pub trait SavedProjects: Send + Sync {
    /// `lines` adds the home of Lines.
    fn list(&self, lines: bool) -> BoxFuture<'static, fl_base::Result<Vec<JsonObject>>>;
}

/// `local` with the server's projects before the scratch folder.
pub fn with_linked_projects(
    mut local: Vec<JsonObject>,
    linked: Option<LinkedProjects>,
) -> Vec<JsonObject> {
    let Some(linked) = linked else { return local };
    let scratch = local.pop();
    let online = linked.online;
    for mut project in linked.projects {
        if project
            .get("projectRoot")
            .is_some_and(serde_json::Value::is_null)
        {
            continue;
        }
        project.insert("location".into(), "server".into());
        if !online {
            project.insert("error".into(), "The server is offline.".into());
        }
        local.push(project);
    }
    local.extend(scratch);
    local
}
