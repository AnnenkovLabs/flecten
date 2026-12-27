//! The branch a repository starts from.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result, abortable, task};
use futures_util::FutureExt;
use futures_util::future::Shared;
use tokio::time::Instant;

use super::{Binary, RunOptions, must_git, run};

const HEAD_RETRY: Duration = Duration::from_secs(2 * 60);

#[derive(Clone)]
struct Lookup {
    head: Shared<BoxFuture<'static, Option<String>>>,
    /// Until when a remote that did not answer is not asked again: every status would wait for it.
    unanswered: Arc<Mutex<Option<Instant>>>,
}

static LOOKUPS: LazyLock<Mutex<HashMap<(PathBuf, String), Lookup>>> =
    LazyLock::new(Default::default);

fn ask(cwd: PathBuf, remote: String) -> Lookup {
    let unanswered = Arc::new(Mutex::new(None));
    let failed = Arc::clone(&unanswered);
    let work = async move {
        let options = RunOptions::default().timeout(Duration::from_secs(10));
        let args = ["ls-remote", "--symref", "--", &remote, "HEAD"];
        let result = run(Binary::Git, &cwd, &args, &options).await;
        let head = result.stdout.lines().next().and_then(|line| {
            let (reference, target) = line.split_once('\t')?;
            (result.ok && target == "HEAD").then(|| reference.strip_prefix("ref: refs/heads/"))?
        });
        if head.is_none() {
            let mut until = failed.lock().unwrap_or_else(PoisonError::into_inner);
            *until = Some(Instant::now() + HEAD_RETRY);
        }
        Ok(head.map(str::to_owned))
    };
    let task = task::detached("default branch", Box::pin(work));
    let head: BoxFuture<'static, Option<String>> =
        Box::pin(task.map(|result| result.ok().flatten()));
    Lookup {
        head: head.shared(),
        unanswered,
    }
}

fn lookup(cwd: &Path, common: &Path, remote: &str) -> Shared<BoxFuture<'static, Option<String>>> {
    let mut lookups = LOOKUPS.lock().unwrap_or_else(PoisonError::into_inner);
    let key = (common.to_owned(), remote.to_owned());
    let stale = lookups.get(&key).is_some_and(|known| {
        let until = known
            .unanswered
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        until.is_some_and(|until| until <= Instant::now())
    });
    if stale {
        lookups.remove(&key);
    }
    lookups
        .entry(key)
        .or_insert_with(|| ask(cwd.to_owned(), remote.to_owned()))
        .head
        .clone()
}

/// The head of the remote, else a local `main` or `master`. `common` is the common git folder.
pub fn default_branch<'a>(
    cwd: &'a Path,
    common: &'a Path,
    remote: Option<&'a str>,
    signal: &'a Abort,
) -> BoxFuture<'a, Result<Option<String>>> {
    Box::pin(async move {
        let options = RunOptions::with_signal(signal);
        if let Some(remote) = remote {
            // The server is asked once; its answer wins over the ref of the day of the clone, which
            // no fetch of an older git moves. Nothing waits for it while that ref is there.
            let shared = lookup(cwd, common, remote);
            if let Some(Some(found)) = shared.clone().now_or_never() {
                return Ok(Some(found));
            }
            let prefix = format!("refs/remotes/{remote}/");
            let head = format!("{prefix}HEAD");
            let args = ["symbolic-ref", "--quiet", &head];
            let local = run(Binary::Git, cwd, &args, &options).await;
            if local.ok
                && let Some(name) = local.stdout.trim_end().strip_prefix(&prefix)
            {
                return Ok(Some(name.to_owned()));
            }
            let found = abortable(Box::pin(shared.map(Ok)), signal).await?;
            if found.is_some() {
                return Ok(found);
            }
        }
        let args = [
            "for-each-ref",
            "--format=%(refname)",
            "refs/heads/main",
            "refs/heads/master",
        ];
        let refs = must_git(cwd, &args, &options).await?;
        let found = ["main", "master"].into_iter().find(|name| {
            refs.lines()
                .any(|line| line == format!("refs/heads/{name}"))
        });
        Ok(found.map(str::to_owned))
    })
}
