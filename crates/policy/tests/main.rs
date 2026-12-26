//! Checks of what a session may do.

// Some tests are for Linux only, and what they use is not needed elsewhere.
#![cfg_attr(not(target_os = "linux"), allow(dead_code, unused_imports))]

mod checkpoints;
mod destructive;
mod folders;
mod grants;
mod holds;
mod lines;
mod protection;
mod read_only;
mod rules;
mod sandbox;
mod saving;
mod secrets;
mod shell;
mod support;
