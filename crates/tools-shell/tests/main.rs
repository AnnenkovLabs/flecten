//! The shell tools as a session runs them.

// Some tests are for Linux only, and what they use is not needed elsewhere.
#![cfg_attr(not(target_os = "linux"), allow(dead_code, unused_imports))]
#![cfg(unix)]

mod bash;
mod bash_sessions;
mod batch;
mod batch_limits;
mod jobs;
mod schemas;
mod support;
mod terminal;
