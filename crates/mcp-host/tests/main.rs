// Some tests are for Linux only, and what they use is not needed elsewhere.
#![cfg_attr(not(target_os = "linux"), allow(dead_code, unused_imports))]
mod bundle;
mod commands;
mod detect;
mod found;
mod shell;
mod state;
