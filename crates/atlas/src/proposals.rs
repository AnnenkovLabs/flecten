//! Changes of an agent to a page of the person, waiting for the person to decide.

use std::path::{Path, PathBuf};

use fl_base::fs::{EntryKind, write_atomic};
use fl_base::json::stringify_pretty;
use fl_base::{Abort, BoxFuture, Error, Result, hash, time};
use fl_proto_services::atlas::{AtlasProposal, AtlasSpace, LocalAtlasSpace};
use serde_json::Value;

use crate::boards::parse_json;
use crate::files::{checked_path, children, root_path, text};

/// A proposal before it has an id.
#[derive(Debug, Clone)]
pub struct NewProposal {
    pub space: LocalAtlasSpace,
    pub path: String,
    pub session_id: Option<String>,
    pub summary: String,
    pub base_revision: Option<String>,
    pub base: String,
    pub text: String,
}

pub(crate) fn wire(space: LocalAtlasSpace) -> AtlasSpace {
    match space {
        LocalAtlasSpace::Project => AtlasSpace::Project,
        LocalAtlasSpace::Personal => AtlasSpace::Personal,
    }
}

fn parse(value: Value) -> Result<AtlasProposal> {
    let proposal =
        AtlasProposal::parse(value).map_err(|issue| Error::invalid(issue.to_string()))?;
    // Proposals on disk belong to a folder of this computer, never to the server space.
    if proposal.space == AtlasSpace::Server {
        return Err(Error::invalid(
            "A proposal cannot belong to the server space",
        ));
    }
    Ok(proposal)
}

/// The proposals of one state folder.
pub struct Proposals {
    root: PathBuf,
    state: PathBuf,
}

impl Proposals {
    pub(crate) fn new(state: &Path) -> Result<Self> {
        Ok(Self {
            root: root_path(state, "atlas-proposals")?,
            state: state.to_owned(),
        })
    }

    pub(crate) fn state(&self) -> &Path {
        &self.state
    }

    pub(crate) async fn add(&self, input: NewProposal, signal: &Abort) -> Result<AtlasProposal> {
        let proposal = AtlasProposal {
            id: hash::uuid(),
            space: wire(input.space),
            path: input.path,
            session_id: input.session_id,
            summary: input.summary,
            base_revision: input.base_revision,
            base: input.base,
            text: input.text,
            created_at: time::now_iso(),
        };
        let value =
            serde_json::to_value(proposal).map_err(|error| Error::internal(error.to_string()))?;
        let proposal = parse(value.clone())?;
        let file = checked_path(&self.root, Some(&format!("{}.json", proposal.id)))?;
        write_atomic(
            &file,
            stringify_pretty(&value).into_bytes(),
            Some(0o600),
            signal,
        )
        .await?;
        Ok(proposal)
    }

    pub(crate) fn read(&self, file: &Path) -> Result<AtlasProposal> {
        parse(parse_json(&text(file)?)?)
    }

    pub(crate) fn file(&self, id: &str) -> Result<PathBuf> {
        checked_path(
            &self.root,
            Some(&format!("{}.json", crate::files::segment(id)?)),
        )
    }

    /// The waiting proposals, of one space or page when named.
    pub fn list<'a>(
        &'a self,
        space: Option<LocalAtlasSpace>,
        path: Option<&'a str>,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<Vec<AtlasProposal>>> {
        Box::pin(async move {
            let mut proposals = Vec::new();
            for item in children(&checked_path(&self.root, None)?)? {
                signal.check()?;
                if item.kind != EntryKind::File || !item.name.ends_with(".json") {
                    continue;
                }
                let value = self.read(&checked_path(&self.root, Some(&item.name))?)?;
                if space.is_none_or(|space| value.space == wire(space))
                    && path.is_none_or(|path| value.path == path)
                {
                    proposals.push(value);
                }
            }
            Ok(proposals)
        })
    }
}
