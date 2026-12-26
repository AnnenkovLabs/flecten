//! The folder, the repository and the settings of a test.

use std::path::Path;
use std::process::Command as Process;
use std::sync::{Arc, Once};

use fl_base::testing::{TempDir, temp_dir};
use fl_config::HarnessConfig;
use serde_json::json;

/// A folder for a test. The ports that sandboxes lease go there too, not to those of the user.
pub fn folder() -> TempDir {
    static LEASES: Once = Once::new();
    LEASES.call_once(|| {
        let leases = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/orchestration");
        // SAFETY: the only write to the environment, before any test of this binary reads it.
        unsafe { std::env::set_var("FLECTEN_SANDBOX_HOME", leases) };
    });
    temp_dir()
}

pub fn git(cwd: &Path, args: &[&str]) -> String {
    let output = Process::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@localhost"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .current_dir(cwd)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// Makes the folder a repository, with a commit of the files when there are any.
pub fn repository(cwd: &Path, files: &[(&str, &str)]) {
    std::fs::create_dir_all(cwd).unwrap();
    git(cwd, &["init", "--quiet"]);
    if files.is_empty() {
        return;
    }
    for (name, text) in files {
        std::fs::write(cwd.join(name), text).unwrap();
    }
    std::fs::write(cwd.join(".gitignore"), ".flecten/\n").unwrap();
    git(cwd, &["add", "--all"]);
    git(cwd, &["commit", "--quiet", "--message", "First"]);
}

/// Two models of the provider `test`, with sandboxes in `sandboxes`.
pub fn config(sandboxes: &Path) -> Arc<HarnessConfig> {
    let model = json!({ "context": 128_000, "output": 1024, "reasoning": false });
    let config = json!({
        "useDefaults": false,
        "provider": "test",
        "model": "lead",
        "sandboxes": { "root": sandboxes },
        "providers": { "test": {
            "protocol": "openai-chat",
            "baseUrl": "http://127.0.0.1:9/v1",
            "apiKey": "key",
            "models": {
                "lead": model,
                "led": { "context": 128_000, "output": 1024, "reasoningLevels": ["low", "high"] },
            },
        } },
    });
    Arc::new(serde_json::from_value(config).unwrap())
}
