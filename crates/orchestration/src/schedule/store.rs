//! The schedules of a project, in `.flecten/schedules.json`.

use std::path::Path;

use fl_base::paths::project_paths;
use fl_base::{BoxFuture, Result};
use fl_proto_services::Validate;
use fl_proto_services::schedule::ScheduleEntry;
use serde::{Deserialize, Serialize};

use super::edit::recovered;
use crate::json_file::JsonFile;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
struct Stored {
    schedules: Vec<ScheduleEntry>,
}

pub(crate) struct ScheduleStore(JsonFile<Stored>);

/// An edit of the whole list.
pub(crate) type Edit = Box<dyn FnOnce(Vec<ScheduleEntry>) -> Result<Vec<ScheduleEntry>> + Send>;

impl ScheduleStore {
    pub(crate) fn new(cwd: &Path) -> Self {
        let path = project_paths(cwd).flecten.join("schedules.json");
        Self(JsonFile::new(path, |value| {
            let mut stored: Stored = fl_base::json::from_value(value)?;
            stored.schedules.validate("schedules")?;
            Ok(Stored {
                schedules: recovered(stored.schedules),
            })
        }))
    }

    pub(crate) async fn list(&self) -> Result<Vec<ScheduleEntry>> {
        Ok(self.0.read().await?.schedules)
    }

    /// Gives the new list when it became another one.
    pub(crate) async fn change(&self, edit: Edit) -> Result<Option<Vec<ScheduleEntry>>> {
        let edit = |stored: Stored| {
            Ok(Stored {
                schedules: edit(stored.schedules)?,
            })
        };
        Ok(self
            .0
            .change(Box::new(edit))
            .await?
            .map(|stored| stored.schedules))
    }

    pub(crate) fn settled(&self) -> BoxFuture<'static, ()> {
        self.0.settled()
    }
}
