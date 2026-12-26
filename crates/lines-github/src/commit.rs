//! One commit that holds the work of a sandbox.

use std::path::{Path, PathBuf};

use fl_base::{Error, Result, env};
use fl_lines::FinishedSandbox;

use crate::git::{Env, Scratch, failure};
use crate::hub::Hub;
use crate::owner::git_value;

/// The sandbox was checked out with the person's line endings, and `Scratch` ignores their settings.
async fn line_endings(path: &Path) -> Vec<String> {
    let mut args = Vec::new();
    for key in ["core.autocrlf", "core.eol"] {
        if let Some(value) = git_value(path, &["config", "--get", key]).await {
            args.extend(["-c".to_owned(), format!("{key}={value}")]);
        }
    }
    args
}

/// What the person ignores outside the files of the repository must not be published either.
async fn copy_excludes(scratch: &Scratch, sandbox: &FinishedSandbox) -> Result<()> {
    let checkout = Path::new(&sandbox.path);
    let args = ["config", "--path", "--get", "core.excludesFile"];
    let own = git_value(checkout, &args).await.map(PathBuf::from);
    let usual = || {
        let config = env::text("XDG_CONFIG_HOME").map(PathBuf::from);
        let home = env::text("HOME").map(|home| Path::new(&home).join(".config"));
        Some(config.or(home)?.join("git").join("ignore"))
    };
    let mut text = String::new();
    let local = Path::new(&sandbox.common_dir).join("info").join("exclude");
    for file in [own.or_else(usual), Some(local)].into_iter().flatten() {
        if let Ok(rules) = std::fs::read_to_string(checkout.join(file)) {
            text.push_str(&rules);
            text.push('\n');
        }
    }
    let info = scratch.dir.join("info");
    std::fs::create_dir_all(&info)?;
    std::fs::write(info.join("exclude"), text)?;
    Ok(())
}

impl Hub {
    /// One commit inside the scratch repository that holds the sandbox's work.
    pub(crate) async fn sandbox_commit(
        &self,
        scratch: &Scratch,
        sandbox: &FinishedSandbox,
        message: &str,
    ) -> Result<String> {
        copy_excludes(scratch, sandbox).await?;
        let checkout = Path::new(&sandbox.path);
        let mut env: Env = self.bot_identity()?;
        env.push(("GIT_WORK_TREE", checkout.into()));
        env.push(("GIT_INDEX_FILE", scratch.dir.join("flecten-index").into()));
        let endings = line_endings(checkout).await;
        let mut add: Vec<&str> = endings.iter().map(String::as_str).collect();
        add.extend(["add", "-A"]);
        for args in [vec!["read-tree", &sandbox.base], add] {
            let out = scratch.run_in(&args, env.clone(), checkout).await?;
            if !out.ok {
                return Err(failure("Could not read the sandbox", &out));
            }
        }
        let tree = scratch.run_in(&["write-tree"], env, checkout).await?;
        let tree = tree.stdout.trim();
        let base = format!("{}^{{tree}}", sandbox.base);
        let before = scratch.run(&["rev-parse", &base]).await?;
        if tree.is_empty() || tree == before.stdout.trim() {
            return Err(Error::invalid("The sandbox has no changes."));
        }
        self.commit_tree(scratch, tree, &[&sandbox.base], message)
            .await
    }
}
