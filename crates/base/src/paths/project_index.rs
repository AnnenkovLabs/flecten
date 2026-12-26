use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::canonical_existing_path;
use crate::{Code, Error, Result, codes, fs, json, time};

const INDEX_FILE: &str = "projects.json";
const MAX_INDEX_BYTES: u64 = 64 * 1024 * 1024;

/// The project index exists and cannot be used.
pub const PROJECT_INDEX_BROKEN: Code = Code::new("project_index_broken");

/// A change reads, edits and writes the whole index.
static CHANGES: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProjectTrust {
    #[default]
    Unknown,
    Trusted,
    Untrusted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProjectLocation {
    /// A clone that a Flecten server made for itself.
    Server,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectEntry {
    pub path: PathBuf,
    pub name: String,
    pub trust: ProjectTrust,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<ProjectLocation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_opened_at: Option<String>,
}

impl ProjectEntry {
    fn new(path: PathBuf, trust: ProjectTrust) -> Self {
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        Self {
            path,
            name,
            trust,
            location: None,
            last_opened_at: None,
        }
    }

    fn is_valid(&self) -> bool {
        self.path.is_absolute()
            && !self.name.is_empty()
            && self
                .last_opened_at
                .as_deref()
                .is_none_or(time::is_utc_datetime)
    }
}

/// The projects of a profile, `<profile>/projects.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProjectIndex {
    version: u32,
    pub selected: Option<PathBuf>,
    pub projects: Vec<ProjectEntry>,
}

impl Default for ProjectIndex {
    fn default() -> Self {
        Self {
            version: 1,
            selected: None,
            projects: Vec::new(),
        }
    }
}

impl ProjectIndex {
    fn find(&mut self, path: &Path) -> Option<&mut ProjectEntry> {
        self.projects
            .iter_mut()
            .find(|project| same_project_path(&project.path, path))
    }
}

/// The real path of an existing project folder.
pub fn canonical_project_path(path: &Path) -> Result<PathBuf> {
    if !path.is_absolute() {
        return Err(Error::invalid("Project path must be absolute"));
    }
    let canonical = canonical_existing_path(path)?;
    if !canonical.is_dir() {
        return Err(Error::invalid("Project path must be a directory"));
    }
    Ok(canonical)
}

/// Whether two canonical paths name the same project. Windows ignores case and the kind of slash.
pub fn same_project_path(left: &Path, right: &Path) -> bool {
    left == right || (cfg!(windows) && windows_key(left) == windows_key(right))
}

fn windows_key(path: &Path) -> String {
    let mut key = path.to_string_lossy().replace('\\', "/").to_lowercase();
    if key.len() > 3 && key.ends_with('/') {
        key.pop();
    }
    key
}

/// The index of a profile, empty when there is none yet. Entries that do not fit are left out.
pub fn read_project_index(profile: &Path) -> Result<ProjectIndex> {
    let broken = |error: Error| {
        Error::new(
            PROJECT_INDEX_BROKEN,
            "Cannot read the project index. Restore projects.json from a backup.",
        )
        .with_source(error)
    };
    let bytes = match fs::read_bounded(&profile.join(INDEX_FILE), MAX_INDEX_BYTES) {
        Ok(bytes) => bytes,
        Err(error) if error.code == codes::NOT_FOUND => return Ok(ProjectIndex::default()),
        Err(error) => return Err(broken(error)),
    };
    let value = json::parse(&crate::strings::lossy(bytes)).map_err(broken)?;
    let projects = value["projects"]
        .as_array()
        .filter(|_| value["version"] == 1);
    let Some(projects) = projects else {
        return Err(broken(Error::invalid("not a project index of version 1")));
    };
    let entry = |value: &Value| {
        ProjectEntry::deserialize(value)
            .ok()
            .filter(ProjectEntry::is_valid)
    };
    Ok(ProjectIndex {
        selected: value["selected"]
            .as_str()
            .map(PathBuf::from)
            .filter(|path| path.is_absolute()),
        projects: projects.iter().filter_map(entry).collect(),
        ..ProjectIndex::default()
    })
}

/// Selects a project and notes the visit, or selects none.
pub fn select_project(profile: &Path, path: Option<&Path>, now: i64) -> Result<ProjectIndex> {
    let canonical = path.map(canonical_project_path).transpose()?;
    change(profile, &|index| {
        if let Some(path) = &canonical {
            if index.find(path).is_none() {
                index
                    .projects
                    .push(ProjectEntry::new(path.clone(), ProjectTrust::Unknown));
            }
            if let Some(project) = index.find(path) {
                project.last_opened_at = Some(time::iso(now));
            }
        }
        index.selected.clone_from(&canonical);
    })
}

/// Forgets a project; its files stay.
pub fn remove_project(profile: &Path, path: &Path) -> Result<ProjectIndex> {
    change(profile, &|index| {
        index
            .projects
            .retain(|project| !same_project_path(&project.path, path));
        index
            .selected
            .take_if(|selected| same_project_path(selected, path));
    })
}

pub fn set_project_trust(profile: &Path, path: &Path, trust: ProjectTrust) -> Result<ProjectIndex> {
    let canonical = canonical_project_path(path)?;
    change(profile, &|index| match index.find(&canonical) {
        Some(project) => project.trust = trust,
        None => index
            .projects
            .push(ProjectEntry::new(canonical.clone(), trust)),
    })
}

/// Adds a project without selecting it; a known one stays as it is.
pub fn add_project(profile: &Path, path: &Path) -> Result<ProjectEntry> {
    let canonical = canonical_project_path(path)?;
    let entry = ProjectEntry::new(canonical.clone(), ProjectTrust::Unknown);
    if let Some(known) = read_project_index(profile)?.find(&canonical) {
        return Ok(known.clone());
    }
    let mut index = change(profile, &|index| {
        if index.find(&canonical).is_none() {
            index.projects.push(entry.clone());
        }
    })?;
    Ok(index.find(&canonical).cloned().unwrap_or(entry))
}

/// A repository cloned by a Flecten server: trusted, because the person chose its address.
pub fn add_server_project(profile: &Path, path: &Path, name: &str) -> Result<ProjectIndex> {
    let canonical = canonical_project_path(path)?;
    let entry = ProjectEntry {
        name: name.to_owned(),
        location: Some(ProjectLocation::Server),
        ..ProjectEntry::new(canonical.clone(), ProjectTrust::Trusted)
    };
    if !entry.is_valid() {
        return Err(Error::invalid("Project name must not be empty"));
    }
    change(profile, &|index| {
        index
            .projects
            .retain(|project| !same_project_path(&project.path, &canonical));
        index.projects.push(entry.clone());
    })
}

fn change(profile: &Path, edit: &dyn Fn(&mut ProjectIndex)) -> Result<ProjectIndex> {
    let _one_at_a_time: MutexGuard<'_, ()> = CHANGES.lock().unwrap_or_else(PoisonError::into_inner);
    let mut index = read_project_index(profile)?;
    edit(&mut index);
    fs::create_dir_durable(profile, Some(0o700))?;
    let text = json::stringify_pretty(&serde_json::to_value(&index)?) + "\n";
    fs::write_atomic_sync(&profile.join(INDEX_FILE), text.as_bytes(), Some(0o600))?;
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::windows_key;
    use std::path::Path;

    #[test]
    fn windows_paths_compare_without_case_and_slash_kind() {
        let key = |path: &str| windows_key(Path::new(path));
        assert_eq!(key(r"C:\Work\App\"), key("c:/work/app"));
        assert_eq!(key(r"C:\"), "c:/");
        assert_ne!(key(r"C:\Work\App"), key(r"C:\Work\App2"));
    }
}
