//! The tool calls of a run, from the permission to the result.

// Some tests are for Linux only, and what they use is not needed elsewhere.
#![cfg_attr(not(target_os = "linux"), allow(dead_code, unused_imports))]

mod ahead;
mod batch;
mod folders;
mod guards;
mod hooks;
mod locks;
mod nested;
mod permissions;
mod protection;
mod registry;
mod requests;
mod review;
mod support;
