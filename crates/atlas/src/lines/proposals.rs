//! Skills a line proposes; the person approves or drops them.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::PoisonError;

use fl_base::fs::write_atomic;
use fl_base::{Abort, BoxFuture, Error, Result, paths};
use fl_proto_services::lines::{LinesProposal, lines_line_id};
use serde::Deserialize;
use serde_json::{Value, json};

use super::ledger::{Book, LedgerKey};
use super::records::typed;
use crate::yaml;

/// The arguments of a proposed skill.
#[derive(Debug, Clone, Deserialize)]
pub struct Proposal {
    pub name: String,
    pub description: String,
    pub body: String,
}

fn name_ok(name: &str) -> Result<()> {
    lines_line_id(name, "", "name").map_err(|issue| Error::invalid(issue.to_string()))
}

impl Proposal {
    /// Reads and checks the arguments of the tool.
    pub fn parse(value: Value) -> Result<Self> {
        let proposal: Self = typed(value)?;
        name_ok(&proposal.name)?;
        if proposal.description.is_empty() || proposal.body.is_empty() {
            return Err(Error::invalid("A skill needs a description and a body"));
        }
        Ok(proposal)
    }
}

/// Stores the skill until the person decides; gives the text for the model.
pub fn propose<'a>(
    book: &'a Book,
    proposal: Proposal,
    signal: &'a Abort,
) -> BoxFuture<'a, Result<String>> {
    Box::pin(async move {
        let Proposal {
            name,
            description,
            body,
        } = proposal;
        let lock = || book.lock().unwrap_or_else(PoisonError::into_inner);
        let root = lock().files.root().to_owned();
        let file = root.join("proposals").join(&name).join("SKILL.md");
        let header = yaml::flow(&json!({ "name": name, "description": description }));
        let text = format!("---\n{header}\n---\n{body}");
        write_atomic(&file, text.into_bytes(), Some(0o600), signal).await?;
        let saving = {
            let mut book = lock();
            book.channels.proposals.retain(|known| known.name != name);
            book.channels
                .proposals
                .push(LinesProposal { name, description });
            book.save(&[LedgerKey::Channels])
        };
        saving.await?;
        Ok("The person will see the proposed skill.".to_owned())
    })
}

/// Moves a folder, copying it where the skills lie on another device.
fn install(from: &Path, to: &Path) -> Result<()> {
    let failed = |error| Error::file("move", from, error);
    match fs::rename(from, to) {
        Err(error) if error.kind() == ErrorKind::CrossesDevices => {
            fs::create_dir(to).map_err(failed)?;
            for entry in fs::read_dir(from).map_err(failed)? {
                let entry = entry.map_err(failed)?;
                fs::copy(entry.path(), to.join(entry.file_name())).map_err(failed)?;
            }
            fs::remove_dir_all(from).map_err(failed)
        }
        result => result.map_err(failed),
    }
}

/// Installs a proposed skill, or removes it.
pub fn resolve_skill<'a>(
    book: &'a Book,
    name: &'a str,
    approve: bool,
) -> BoxFuture<'a, Result<()>> {
    Box::pin(async move {
        name_ok(name)?;
        let lock = || book.lock().unwrap_or_else(PoisonError::into_inner);
        let path = lock().files.root().join("proposals").join(name);
        if approve {
            let folder = paths::home_dir().join(".flecten").join("skills");
            fs::create_dir_all(&folder).map_err(|error| Error::file("create", &folder, error))?;
            let target = folder.join(name);
            if target.exists() {
                return Err(Error::invalid(format!(
                    "A skill named {name} already exists."
                )));
            }
            install(&path, &target)?;
        } else {
            fs::remove_dir_all(&path).map_err(|error| Error::file("remove", &path, error))?;
        }
        let saving = {
            let mut book = lock();
            book.channels.proposals.retain(|known| known.name != name);
            book.save(&[LedgerKey::Channels])
        };
        saving.await
    })
}
