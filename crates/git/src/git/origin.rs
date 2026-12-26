//! Host and repository of a remote address.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use fl_base::BoxFuture;

use super::{Binary, RunOptions, run};

/// Where a remote address points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub host: String,
    /// `owner/name`.
    pub repo: String,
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
