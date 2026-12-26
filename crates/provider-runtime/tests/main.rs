//! The runtime against local servers: routing, keys, accounts and pictures.

// Some tests are for Linux only, and what they use is not needed elsewhere.
#![cfg_attr(not(target_os = "linux"), allow(dead_code, unused_imports))]

mod accounts;
mod chatgpt;
mod failover;
mod images;
mod registry;
mod support;
