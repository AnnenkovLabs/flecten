//! Repositories cloned on the server.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use fl_base::paths::{ProjectLocation, add_server_project, canonical_path, read_project_index};
use fl_base::redact::redact;
use fl_base::{Error, Result};
use fl_daemon_core::workspace_id;
use serde_json::{Value, json};
use tokio::process::Command;
use tokio::time::timeout;

use super::host::{ServerHost, read_meta, save_meta};

const CLONE: Duration = Duration::from_secs(10 * 60);

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['.', '-'])
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

/// The folder a repository address is cloned into; refuses an address `git` should not follow.
pub(crate) fn clone_folder(url: &str, name: Option<&str>) -> Result<String> {
    let at = url.find('@').filter(|at| *at > 0);
    let scp = !url.contains("://") && at.is_some_and(|at| url.find(':') > Some(at));
    let parsed = url::Url::parse(url).ok();
    let known = parsed
        .as_ref()
        .is_some_and(|parsed| matches!(parsed.scheme(), "https" | "ssh" | "git"));
    if url.starts_with('-') || (!scp && !known) {
        return Err(Error::invalid("Use an https, ssh or git address."));
    }
    let path = match &parsed {
        Some(parsed) => parsed.path(),
        None => url.rsplit(':').next().unwrap_or_default(),
    };
    let last = path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    let last = last.strip_suffix(".git").unwrap_or(last);
    let folder = name.unwrap_or(last);
    if !valid_name(folder) {
        let message = "Choose a name of letters, digits, dots, dashes and underscores.";
        return Err(Error::invalid(message));
    }
    Ok(folder.to_owned())
}

async fn git_clone(url: &str, target: &Path) -> Result<()> {
    let mut command = Command::new("git");
    command
        .args([
            "-c",
            "protocol.ext.allow=never",
            "-c",
            "protocol.file.allow=never",
        ])
        .args(["clone", "--", url])
        .arg(target)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let output = match timeout(CLONE, command.output()).await {
        Ok(output) => Some(output?),
        Err(_) => None,
    };
    if output
        .as_ref()
        .is_some_and(|output| output.status.success())
    {
        return Ok(());
    }
    let stderr = output.map(|output| String::from_utf8_lossy(&output.stderr).into_owned());
    let stderr = stderr.unwrap_or_default();
    let lines: Vec<&str> = stderr.trim().split('\n').collect();
    let tail = lines[lines.len().saturating_sub(3)..].join(" ");
    let message = if tail.is_empty() {
        "git clone failed"
    } else {
        &tail
    };
    Err(Error::invalid(redact(message).into_owned()))
}

impl ServerHost {
    /// `git` itself must be able to reach the repository: there is no GitHub App credential yet.
    pub(crate) async fn clone_project(&self, url: String, name: Option<String>) -> Result<Value> {
        let folder = clone_folder(&url, name.as_deref())?;
        let profile = &self.options.profile;
        let root = profile.join("projects");
        let target = root.join(&folder);
        if target.exists() {
            return Err(Error::invalid(format!("{folder} already exists.")));
        }
        let mut builder = tokio::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        builder.mode(0o700);
        builder.create(&root).await?;
        if let Err(error) = git_clone(&url, &target).await {
            let _ = tokio::fs::remove_dir_all(&target).await;
            return Err(error);
        }
        let path = canonical_path(&target)?;
        add_server_project(profile, &path, &folder)?;
        let path = path.to_string_lossy().into_owned();
        let remote = redact(&url).into_owned();
        let mut meta = read_meta(profile)?;
        meta.remotes.insert(path.clone(), remote.clone());
        save_meta(profile, &meta).await?;
        Ok(json!({ "project": { "path": path, "name": folder, "remote": remote } }))
    }

    pub(crate) async fn remove(&self, path: String) -> Result<Value> {
        let profile = &self.options.profile;
        let project = read_project_index(profile)?
            .projects
            .into_iter()
            .find(|item| {
                item.path.to_string_lossy() == path
                    && item.location == Some(ProjectLocation::Server)
            })
            .ok_or_else(|| Error::invalid("That is not a project of this server."))?;
        let registry = &self.options.registry;
        if let Some(workspace) = registry.get(&workspace_id(&path)) {
            if !workspace.restartable().await? {
                return Err(Error::invalid(
                    "Wait for the work in this project to finish.",
                ));
            }
            registry.close(workspace.id(), false).await?;
        }
        fl_base::paths::remove_project(profile, &project.path)?;
        match tokio::fs::remove_dir_all(&project.path).await {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
        let mut meta = read_meta(profile)?;
        meta.remotes.remove(&path);
        save_meta(profile, &meta).await?;
        Ok(json!({}))
    }
}
