//! Host and repository of a remote address.

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use fl_base::BoxFuture;

use super::spawn::execute;
use super::{Binary, RunOptions, run};

/// Where a remote address points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub host: String,
    /// `owner/name`.
    pub repo: String,
}

/// The name `~/.ssh/config` gives the address of `origin`: `git@github-work:owner/repo` is GitHub.
pub(super) async fn through_ssh_config(
    cwd: &Path,
    url: &str,
    origin: Origin,
    options: &RunOptions,
) -> Origin {
    if url.starts_with("https://") {
        return origin;
    }
    let args = ["-G", "--", origin.host.as_str()];
    let answer = execute("ssh".into(), cwd, &args, options).await;
    match answer.ok.then(|| alias_target(&answer.stdout)).flatten() {
        Some(host) => Origin { host, ..origin },
        None => origin,
    }
}

/// The host `ssh -G` connects to; `None` when it is only an address, which `gh` knows nothing of.
fn alias_target(settings: &str) -> Option<String> {
    let host = settings
        .lines()
        .find_map(|line| line.strip_prefix("hostname "))?;
    // GitHub serves SSH over port 443 under this second name.
    if host == "ssh.github.com" {
        return Some("github.com".to_owned());
    }
    host.parse::<IpAddr>().is_err().then(|| host.to_owned())
}

/// Reads an `https://`, `ssh://` or `user@host:path` address of a two-part repository.
pub fn parse_origin(value: &str) -> Option<Origin> {
    let text = value.trim_end();
    let (host, path) = if text.starts_with("https://") || text.starts_with("ssh://") {
        let url = url::Url::parse(text).ok()?;
        let path = url.path();
        (
            url.host_str()?.to_owned(),
            path.strip_prefix('/').unwrap_or(path).to_owned(),
        )
    } else {
        let address = text.rsplit('@').next()?;
        let (host, path) = address.split_once(':')?;
        // One letter is a Windows drive, not a host.
        if host.chars().count() < 2 || host.contains(['/', '\\']) {
            return None;
        }
        (
            host.to_owned(),
            path.strip_prefix('/').unwrap_or(path).to_owned(),
        )
    };
    let path = path.strip_suffix(".git").unwrap_or(&path);
    let (owner, name) = path.split_once('/')?;
    let two = !owner.is_empty() && !name.is_empty() && !name.contains('/');
    (two && !host.is_empty()).then(|| Origin {
        host,
        repo: path.to_owned(),
    })
}

static KNOWN: LazyLock<Mutex<HashMap<PathBuf, Option<String>>>> = LazyLock::new(Default::default);

/// Host and repository of `origin`, the same on every computer that has a clone.
// ponytail: remembered until restart; watch the git config if people change `origin` on the fly.
pub fn repository_of(cwd: &Path) -> BoxFuture<'_, Option<String>> {
    Box::pin(async move {
        let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = known().get(cwd) {
            return found.clone();
        }
        let options = RunOptions::default().timeout(Duration::from_secs(3));
        let result = run(
            Binary::Git,
            cwd,
            &["config", "--get", "remote.origin.url"],
            &options,
        )
        .await;
        let found = result
            .ok
            .then(|| parse_origin(&result.stdout))
            .flatten()
            .map(|origin| format!("{}/{}", origin.host, origin.repo).to_lowercase());
        known().insert(cwd.to_owned(), found.clone());
        found
    })
}

#[cfg(test)]
mod tests {
    use super::alias_target;

    #[test]
    fn an_alias_of_ssh_names_its_host() {
        let target = |host: &str| alias_target(&format!("user git\nhostname {host}\nport 22\n"));
        assert_eq!(target("github.com").as_deref(), Some("github.com"));
        assert_eq!(target("ssh.github.com").as_deref(), Some("github.com"));
        assert_eq!(target("10.0.0.7"), None);
    }
}
