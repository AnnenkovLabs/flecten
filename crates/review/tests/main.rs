//! Tests of the review rules, whole runs and dictation.

// Some tests are for Linux only, and what they use is not needed elsewhere.
#![cfg_attr(not(target_os = "linux"), allow(dead_code, unused_imports))]

mod findings;
mod rules;
mod run;
mod runs;
mod scope;
mod service;
mod support;
mod voice;
