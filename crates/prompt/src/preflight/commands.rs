//! The commands that check a workspace, read from its manifests.

use std::path::Path;

pub(super) struct Detected {
    pub commands: Vec<String>,
    /// The one to run after a change.
    pub primary: Option<String>,
}

pub(super) fn detect(cwd: &Path) -> Detected {
    let mut commands = Vec::new();
    let mut primary: Option<String> = None;
    let package = std::fs::read_to_string(cwd.join("package.json"))
        .ok()
        .and_then(|text| fl_base::json::parse(&text).ok());
    if let Some(package) = package {
        let bun = package
            .get("packageManager")
            .and_then(|manager| manager.as_str())
            .is_some_and(|manager| manager.starts_with("bun"))
            || fl_base::env::which("bun").is_some();
        let runner = if bun { "bun run" } else { "npm run" };
        for key in ["test", "check", "typecheck", "lint", "build"] {
            let Some(script) = package
                .get("scripts")
                .and_then(|scripts| scripts.get(key))
                .and_then(|script| script.as_str())
            else {
                continue;
            };
            // `bun test` is Bun's own runner: right only when the script is exactly that.
            let own_runner =
                key == "test" && bun && script.split_whitespace().take(2).eq(["bun", "test"]);
            let command = if own_runner {
                "bun test".to_owned()
            } else {
                format!("{runner} {key}")
            };
            commands.push(format!("{key}: {command}"));
            if primary.is_none() && matches!(key, "test" | "check" | "typecheck") {
                primary = Some(command);
            }
        }
    }
    let mut add = |label: &str, command: &str| {
        commands.push(format!("{label}: {command}"));
        primary.get_or_insert_with(|| command.to_owned());
    };
    if cwd.join("pyproject.toml").is_file() {
        let pytest = fl_base::env::which("pytest").is_some();
        add(
            "python",
            if pytest {
                "pytest -q"
            } else {
                "python3 -m pytest -q"
            },
        );
    }
    if cwd.join("Cargo.toml").is_file() {
        add("rust", "cargo test");
    }
    if cwd.join("go.mod").is_file() {
        add("go", "go test ./...");
    }
    Detected { commands, primary }
}
