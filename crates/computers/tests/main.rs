#![allow(clippy::unwrap_used, clippy::expect_used)]
// Some tests are for Linux only, and what they use is not needed elsewhere.
#![cfg_attr(not(target_os = "linux"), allow(dead_code, unused_imports))]

mod folders;
mod proof;
mod routes;
#[cfg(unix)]
mod ssh;
mod waits;
