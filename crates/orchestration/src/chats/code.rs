//! Code that travels between computers as a git bundle. The app implements it over the crate that
//! moves chats, which stands above this one.

use std::path::PathBuf;

use fl_base::{Abort, BoxFuture, Result};
use fl_exec::sandbox::{SandboxApply, SandboxManager};
use fl_proto_services::chats::Code;

/// A folder to pack, uncommitted work included.
#[derive(Debug, Clone)]
pub struct PackOrder {
    pub folder: PathBuf,
    /// Folder of the package, made anew.
    pub dir: PathBuf,
    pub id: String,
    /// Commits the other side has: their history stays here.
    pub known: Vec<String>,
    /// Parent of the packed commit instead of HEAD; the other side must have it.
    pub base: Option<String>,
}

/// Work that came back, to be put into a folder.
#[derive(Debug, Clone)]
pub struct ApplyOrder {
    pub folder: PathBuf,
    pub dir: PathBuf,
    pub code: Code,
    /// The commit that travelled there.
    pub base: String,
}

/// Code that arrived for a chat of this project.
pub struct LandOrder {
    pub cwd: PathBuf,
    pub dir: PathBuf,
    pub code: Code,
    pub chat: String,
    pub title: String,
    pub sandboxes: SandboxManager,
}

/// The sandbox that holds code that arrived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Landed {
    pub folder: String,
    pub branch: String,
}

/// Packs, lands and applies code. Work goes on when nobody waits for it any more.
pub trait CodeTravel: Send + Sync {
    /// Folder of a package in the profile; fails in a runtime without one.
    fn package(&self, id: &str) -> Result<PathBuf>;

    /// `host/owner/name` of the origin of a folder.
    fn repository(&self, folder: PathBuf) -> BoxFuture<'static, Option<String>>;

    /// Commits of a folder, newest first, for the other side to say which it has.
    fn commits(&self, folder: PathBuf, signal: Abort) -> BoxFuture<'static, Result<Vec<String>>>;

    fn pack(&self, order: PackOrder, signal: Abort) -> BoxFuture<'static, Result<Code>>;

    /// Keeps a commit from being collected while the chat may bring changes against it.
    fn keep(
        &self,
        folder: PathBuf,
        chat: String,
        commit: String,
        signal: Abort,
    ) -> BoxFuture<'static, Result<()>>;

    /// The difference as uncommitted changes, whole or not at all.
    fn apply(&self, order: ApplyOrder, signal: Abort) -> BoxFuture<'static, Result<SandboxApply>>;

    /// A sandbox with the code. A repeat for the same chat answers the same sandbox.
    fn land(&self, order: LandOrder, signal: Abort) -> BoxFuture<'static, Result<Landed>>;

    /// Empties a folder made for a chat of what landed there, unless somebody worked in it.
    fn unland(
        &self,
        folder: PathBuf,
        work: String,
        signal: Abort,
    ) -> BoxFuture<'static, Result<()>>;
}
