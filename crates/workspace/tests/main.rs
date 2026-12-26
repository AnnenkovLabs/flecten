//! Behaviour tests of fl-workspace.

#![recursion_limit = "256"]

mod files;
mod project;
#[cfg(unix)]
mod pull_lookups;
#[cfg(unix)]
mod pulls;
mod sqlite;
#[cfg(unix)]
mod terminal;
mod viewers;
