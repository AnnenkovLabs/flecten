//! The fetch that runs behind a status, so that the panel knows what the remote has.

use std::path::Path;
use std::time::Duration;

use fl_base::{Error, Result};
use fl_git::git::{
    Binary, PUSH_TIMEOUT, RunOptions, current_branch, git_dirs, run, selected_remote,
};
use tokio::time::Instant;

use super::{Inner, Shared, lock};

const FETCH_INTERVAL: Duration = Duration::from_secs(45);
/// After a failure: a refused sign-in may make an SSH key ask each time, a lost network comes back.
const FAILED_INTERVAL: Duration = Duration::from_secs(30 * 60);

impl Inner {
    pub(super) async fn fetch_remote(&self, cwd: &Path) -> Result<()> {
        let options = RunOptions::with_signal(self.scope.abort());
        let Some(dirs) = git_dirs(cwd, &options).await else {
            return Ok(());
        };
        let cell = {
            let mut fetched = lock(&self.fetched);
            match fetched.get(&dirs.common) {
                Some((at, cell))
                    if match cell.get() {
                        Some(true) => at.elapsed() < FETCH_INTERVAL,
                        Some(false) => at.elapsed() < FAILED_INTERVAL,
                        // One that still runs is not started a second time.
                        None => true,
                    } =>
                {
                    cell.clone()
                }
                _ => {
                    let cell = Shared::<bool>::default();
                    fetched.insert(dirs.common.clone(), (Instant::now(), cell.clone()));
                    cell
                }
            }
        };
        cell.get_or_try_init(|| async {
            let branch = current_branch(cwd, &options).await;
            let found = selected_remote(cwd, branch.as_deref(), &options).await?;
            let mut worked = true;
            if let Some(remote) = found.remote {
                let args = [
                    "fetch",
                    "--quiet",
                    "--no-tags",
                    "--prune",
                    // A `git pull` of the person that runs meanwhile reads that file.
                    "--no-write-fetch-head",
                    "--",
                    &remote,
                ];
                let slow = options.clone().timeout(PUSH_TIMEOUT);
                // ponytail: git tells a refused sign-in from no network only in its words, so
                // any failure counts.
                worked = run(Binary::Git, cwd, &args, &slow).await.ok;
                lock(&self.reading).remove(cwd);
                // The pause counts from the end, so a remote that does not answer gets one too.
                if let Some((at, _)) = lock(&self.fetched).get_mut(&dirs.common) {
                    *at = Instant::now();
                }
            }
            Ok::<_, Error>(worked)
        })
        .await?;
        Ok(())
    }

    /// A push or an update of the person reached the remote, so the pause after a failure ends.
    pub(super) async fn allow_fetch(&self, cwd: &Path) {
        let options = RunOptions::with_signal(self.scope.abort());
        if let Some(dirs) = git_dirs(cwd, &options).await {
            let mut fetched = lock(&self.fetched);
            if fetched
                .get(&dirs.common)
                .is_some_and(|(_, cell)| cell.get() == Some(&false))
            {
                fetched.remove(&dirs.common);
            }
        }
    }
}
