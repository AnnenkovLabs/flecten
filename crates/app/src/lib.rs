//! The app: every part of the harness put together for one project, its commands and the sidecar.

mod commands;
pub mod daemon;
mod live;
mod ports;
mod profile;
mod service;
mod sidecar;
mod tools;

pub use commands::ProfileProjects;
pub use profile::SCRATCH_DIR;
pub use service::{AppInfo, AppOptions, AppService, LinePush, LinesOutput};
pub use sidecar::{SidecarArgs, run_sidecar};
