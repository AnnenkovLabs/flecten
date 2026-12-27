//! Both spaces of this computer and what spans them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::fs::EntryKind;
use fl_base::{Abort, BoxFuture, Result, env, paths};
use fl_proto_services::atlas::{
    ATLAS_PERSONAL_DIR, ATLAS_PROJECT_DIR, AtlasSearchHit, AtlasSpace, LocalAtlasSpace,
};
use serde_json::Value;

use crate::boards::{board_meta, save_board};
use crate::card::save_card;
use crate::catalog::Catalog;
use crate::files::{checked_path, children, exists, invalid_path, locked, root_path, segment};
use crate::kanban::{LegacyBoard, read_state};
use crate::links::wiki_links;
use crate::proposals::Proposals;
use crate::space::Space;
use crate::watch::Emit;

/// A board brought over from the earlier Kanban.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ImportedBoard {
    pub id: String,
    pub space: LocalAtlasSpace,
    pub path: String,
}

/// The Atlas of one chat: the person's space and, inside a project, the project's.
pub struct Atlas {
    proposals: Arc<Proposals>,
    project: Option<Arc<Space>>,
    personal: Arc<Space>,
    profile: PathBuf,
}

/// `<FLECTEN_PROFILE or ~/.flecten>`.
fn profile() -> PathBuf {
    let set = env::product("PROFILE").map(|value| value.trim().to_owned());
    set.filter(|value| !value.is_empty())
        .map_or_else(|| paths::home_dir().join(".flecten"), PathBuf::from)
}

fn project_space(project: &Path, proposals: &Arc<Proposals>, profile: &Path) -> Result<Arc<Space>> {
    Ok(Arc::new(Space::new(
        LocalAtlasSpace::Project,
        root_path(project, ATLAS_PROJECT_DIR)?,
        Some(project.to_owned()),
        proposals.clone(),
        profile.to_owned(),
    )))
}

impl Atlas {
    /// The same spaces for work that outlives the borrow.
    pub(crate) fn handle(&self) -> Self {
        Self {
            proposals: self.proposals.clone(),
            project: self.project.clone(),
            personal: self.personal.clone(),
            profile: self.profile.clone(),
        }
    }

    /// `cwd` holds the state folder; `project` is nothing in a chat without one.
    pub fn new(cwd: &Path, project: Option<&Path>) -> Result<Self> {
        Self::with_profile(cwd, project, profile())
    }

    /// `new` with the person's folder named.
    pub fn with_profile(cwd: &Path, project: Option<&Path>, profile: PathBuf) -> Result<Self> {
        let proposals = Arc::new(Proposals::new(&paths::resolve_state_root(cwd))?);
        let space = match project {
            Some(project) => Some(project_space(project, &proposals, &profile)?),
            None => None,
        };
        let personal = Arc::new(Space::new(
            LocalAtlasSpace::Personal,
            root_path(&profile, ATLAS_PERSONAL_DIR)?,
            project.map(Path::to_owned),
            proposals.clone(),
            profile.clone(),
        ));
        Ok(Self {
            proposals,
            project: space,
            personal,
            profile,
        })
    }

    /// The changes waiting for the person.
    pub fn proposals(&self) -> &Proposals {
        &self.proposals
    }

    fn spaces(&self) -> impl Iterator<Item = &Arc<Space>> {
        self.project.iter().chain([&self.personal])
    }

    /// The named space; without a name the project's, or the person's where there is no project.
    pub fn space(&self, key: Option<LocalAtlasSpace>) -> Result<Arc<Space>> {
        match key {
            Some(LocalAtlasSpace::Personal) => Ok(self.personal.clone()),
            Some(LocalAtlasSpace::Project) => self.project.clone().ok_or_else(invalid_path),
            None => Ok(self.project.as_ref().unwrap_or(&self.personal).clone()),
        }
    }

    /// Reports changes of both spaces. Must be called inside the runtime.
    pub fn watch(&self, emit: Emit) {
        self.spaces().for_each(|space| space.watch(emit.clone()));
    }

    /// Ends the watches.
    pub fn close(&self) {
        self.spaces().for_each(|space| space.close());
    }

    /// The content of the named space, or of both.
    pub fn catalogs<'a>(
        &'a self,
        key: Option<LocalAtlasSpace>,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<Vec<Arc<Catalog>>>> {
        Box::pin(async move {
            let spaces = match key {
                Some(key) => vec![self.space(Some(key))?],
                None => self.spaces().cloned().collect(),
            };
            let mut catalogs = Vec::new();
            for space in spaces {
                catalogs.push(space.catalog(signal).await?);
            }
            Ok(catalogs)
        })
    }

    /// Title hits of every space first, then hits in the text. The usual limit is 30.
    pub fn search<'a>(
        &'a self,
        query: &'a str,
        key: Option<LocalAtlasSpace>,
        limit: Option<usize>,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<Vec<AtlasSearchHit>>> {
        Box::pin(async move {
            let limit = limit.unwrap_or(30);
            let catalogs = self.catalogs(key, signal).await?;
            let mut hits = Vec::new();
            for titles in [true, false] {
                for catalog in &catalogs {
                    let room = limit - hits.len();
                    hits.extend(catalog.search(query, titles, room));
                }
            }
            Ok(hits)
        })
    }

    /// The files behind the `[[links]]` of a message.
    pub fn mentioned<'a>(
        &'a self,
        prompt: &'a str,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<Vec<PathBuf>>> {
        Box::pin(async move {
            let mut names: indexmap::IndexSet<_> = wiki_links(prompt).into_iter().collect();
            let mut files = indexmap::IndexSet::new();
            if !names.is_empty() {
                for catalog in self.catalogs(None, signal).await? {
                    let mut left = indexmap::IndexSet::new();
                    for name in names {
                        match catalog.resolve(name) {
                            Some((path, _)) => {
                                let root = Path::new(&catalog.root);
                                files.insert(checked_path(root, Some(path))?);
                            }
                            None => drop(left.insert(name)),
                        }
                    }
                    names = left;
                }
            }
            Ok(files.into_iter().collect())
        })
    }

    /// Writes a proposal, or the person's edit of it, over the page it was made for.
    pub fn accept<'a>(
        &'a self,
        id: &'a str,
        text: Option<&'a str>,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let file = self.proposals.file(id)?;
            let _lock = locked(&file, self.proposals.state(), signal).await?;
            let proposal = self.proposals.read(&file)?;
            let space = self.space(Some(local(proposal.space)?))?;
            let revision = space
                .write(
                    &proposal.path,
                    text.unwrap_or(&proposal.text),
                    proposal.base_revision.as_deref(),
                    signal,
                )
                .await?;
            remove(&file)?;
            Ok(revision)
        })
    }

    /// Drops a proposal.
    pub fn reject<'a>(&'a self, id: &'a str, signal: &'a Abort) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let file = self.proposals.file(id)?;
            let _lock = locked(&file, self.proposals.state(), signal).await?;
            let proposal = self.proposals.read(&file)?;
            self.space(Some(local(proposal.space)?))?
                .changed(&proposal.path);
            remove(&file)
        })
    }

    /// Brings the boards of the earlier Kanban over; a board that is here already is skipped.
    pub fn import_kanban<'a>(
        &'a self,
        input: Value,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<Vec<ImportedBoard>>> {
        Box::pin(async move {
            let mut imported = Vec::new();
            for board in read_state(input)? {
                signal.check()?;
                imported.extend(self.import(board, signal).await?);
            }
            Ok(imported)
        })
    }

    async fn import(&self, board: LegacyBoard, signal: &Abort) -> Result<Option<ImportedBoard>> {
        let project = board.project.filter(|path| Path::new(path).is_dir());
        let target = match &project {
            Some(path) => project_space(Path::new(path), &self.proposals, &self.profile)?,
            None => self.personal.clone(),
        };
        let root = target.root();
        let id = board.meta.id.clone();
        let path = format!("boards/{}", segment(&id)?);
        let file = checked_path(root, Some(&format!("{path}/board.json")))?;
        let _lock = locked(&file, &self.profile, signal).await?;
        for folder in children(&checked_path(root, Some("boards"))?)? {
            if folder.kind != EntryKind::Dir {
                continue;
            }
            let name = format!("boards/{}", folder.name);
            let record = checked_path(root, Some(&format!("{name}/board.json")))?;
            if record.exists() && board_meta(root, &name)?.id == id {
                return Ok(None);
            }
        }
        if file.exists() {
            return Err(exists());
        }
        for card in board.cards {
            save_card(root, &path, card, None, signal).await?;
        }
        save_board(root, &path, board.meta, signal).await?;
        let space = target.key();
        if let Ok(local) = self.space(Some(space))
            && local.root() == root
        {
            local.changed(&path);
        }
        Ok(Some(ImportedBoard { id, space, path }))
    }
}

fn local(space: AtlasSpace) -> Result<LocalAtlasSpace> {
    match space {
        AtlasSpace::Project => Ok(LocalAtlasSpace::Project),
        AtlasSpace::Personal => Ok(LocalAtlasSpace::Personal),
        AtlasSpace::Server => Err(invalid_path()),
    }
}

fn remove(file: &Path) -> Result<()> {
    std::fs::remove_file(file).map_err(|error| fl_base::Error::file("remove", file, error))
}
