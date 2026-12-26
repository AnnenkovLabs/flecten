//! The crate as its callers use it: real processes, real terminals and real repositories.

// Some tests are for Linux only, and what they use is not needed elsewhere.
#![cfg_attr(not(target_os = "linux"), allow(dead_code, unused_imports))]

#[cfg(unix)]
mod confined;
#[cfg(unix)]
mod job_output;
#[cfg(unix)]
mod jobs;
#[cfg(unix)]
mod output_log;
mod screen;
#[cfg(unix)]
mod shells;
#[cfg(unix)]
mod support;
#[cfg(unix)]
mod terminals;
#[cfg(unix)]
mod worktree_ports;
#[cfg(unix)]
mod worktree_work;
#[cfg(unix)]
mod worktrees;
