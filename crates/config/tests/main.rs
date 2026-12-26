// Some tests are for Linux only, and what they use is not needed elsewhere.
#![cfg_attr(not(target_os = "linux"), allow(dead_code, unused_imports))]
mod docs;
#[cfg(target_os = "linux")]
mod keychain;
mod load;
mod old_files;
mod profile;
mod rules;
mod save;
mod shared;

use std::path::Path;

use fl_base::Result;
use fl_config::{HarnessConfig, LoadEnv, SecretBackend, load_config_with, set_secret_backend};
use serde_json::Value;

async fn load(directory: &Path) -> Result<HarnessConfig> {
    // Never the keychain of the machine that runs the tests.
    set_secret_backend(Some(SecretBackend::File));
    load_config_with(directory, None, LoadEnv::default()).await
}

fn write(directory: &Path, value: &Value) {
    std::fs::write(directory.join("flecten.config.json"), value.to_string()).unwrap();
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}
