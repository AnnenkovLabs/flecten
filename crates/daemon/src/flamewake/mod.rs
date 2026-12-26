//! Flamewake, the voice agent of the desktop: a child of the daemon that speaks JSON lines.

mod commands;
mod deliver;
mod engine;
mod follow;
mod history;
mod models;
mod output;
mod pass;
mod process;
mod request;
mod routes;
#[cfg(test)]
mod tests;
mod think;

pub(crate) use engine::{Flamewake, FlamewakeOptions};
pub(crate) use routes::route;
