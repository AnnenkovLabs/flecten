// Some tests are for Linux only, and what they use is not needed elsewhere.
#![cfg_attr(not(target_os = "linux"), allow(dead_code, unused_imports))]
mod archives;
mod fixtures;
mod installing;
mod packages;
mod permissions;
mod stores;
