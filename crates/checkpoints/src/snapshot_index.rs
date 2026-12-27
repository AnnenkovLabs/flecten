//! Keeping the shadow index up to date with the workspace.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use fl_base::{BoxFuture, Result, task};
use tokio::time::Instant;

use crate::formats::{attributed_paths, nul_input, nul_list};
use crate::shadow_git::{Call, find_user_repo, person_excludes};
use crate::snapshot_sort::{Sorted, sort_out};
use crate::snapshot_types::Snapshot;
use crate::snapshots::{Inner, TIME_LIMIT, WORKSPACE_LIMIT};

const MAX_SCAN_BYTES: usize = 16 * 1024 * 1024;
const UNLISTABLE: &str = "could not list workspace files";
const EXCLUDES: [&str; 4] = [
    "/.flecten/",
    "/.liquid/",
    "/.flecten-migration/",
    "/.flecten-scratch/",
];

impl Inner {
    /// Changed, deleted and new files relative to the shadow index, honoring `.gitignore`.
    pub(crate) async fn scan(
        &self,
        deadline: Instant,
        cached: bool,
    ) -> Result<Result<Vec<String>, String>> {
        let mut args = vec!["ls-files", "-z", "-m", "-d", "-o", "--exclude-standard"];
        if cached {
            args.push("-c");
        }
        let call = Call {
            max_output: Some(MAX_SCAN_BYTES),
            ..Call::until(deadline)
        };
        let out = self.git.run(&args, call).await?;
        let reason = if out.timed_out {
            TIME_LIMIT
        } else if out.truncated {
            WORKSPACE_LIMIT
        } else if out.code != 0 {
            UNLISTABLE
        } else {
            let mut seen = HashSet::new();
            let mut paths = nul_list(&out.stdout);
            paths.retain(|path| seen.insert(path.clone()));
            let paths = self.open_nested(paths, deadline).await?;
            if paths.len() <= self.limits.max_paths {
                return Ok(Ok(paths));
            }
            WORKSPACE_LIMIT
        };
        Ok(Err(reason.to_owned()))
    }

    /// Hashes the paths and the forced ignored files into the index.
    pub(crate) async fn update(
        &self,
        paths: Vec<String>,
        deadline: Instant,
        forced: &[String],
    ) -> Result<Result<Sorted, String>> {
        if paths.len() > self.limits.max_paths {
            return Ok(Err(WORKSPACE_LIMIT.to_owned()));
        }
        let (work_tree, limits) = (self.git.work_tree.clone(), self.limits);
        let forced = forced.to_vec();
        let sorted = task::blocking(
            "look at workspace files",
            Box::new(move || Ok(sort_out(&work_tree, limits, paths, forced, deadline))),
        )
        .await?;
        let mut sorted = match sorted {
            Ok(sorted) => sorted,
            Err(reason) => return Ok(Err(reason.to_owned())),
        };
        {
            let mut state = self.state();
            for (path, private) in std::mem::take(&mut sorted.modes) {
                match private {
                    Some(mode) => state.private.insert(path, mode),
                    None => state.private.remove(&path),
                };
            }
        }
        let ready = std::mem::take(&mut sorted.ready);
        for (index, chunk) in ready.chunks(limits.chunk_paths.max(1)).enumerate() {
            if Instant::now() >= deadline {
                for path in &ready[index * limits.chunk_paths.max(1)..] {
                    sorted.give_up(path);
                }
                break;
            }
            self.update_chunk(chunk, &mut sorted, deadline).await?;
        }
        Ok(Ok(sorted))
    }

    /// Halves a failing chunk until the path that fails is alone.
    fn update_chunk<'a>(
        &'a self,
        chunk: &'a [String],
        sorted: &'a mut Sorted,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if Instant::now() < deadline {
                let call = Call {
                    input: Some(nul_input(chunk)),
                    ..Call::until(deadline)
                };
                let args = ["update-index", "--add", "--remove", "-z", "--stdin"];
                let out = self.git.run(&args, call).await?;
                if out.code == 0 && !out.timed_out {
                    self.state().index_changed();
                    return Ok(());
                }
                self.git.clear_lock()?;
                if !out.timed_out && chunk.len() > 1 {
                    let (left, right) = chunk.split_at(chunk.len() / 2);
                    self.update_chunk(left, sorted, deadline).await?;
                    return self.update_chunk(right, sorted, deadline).await;
                }
            }
            for path in chunk {
                sorted.give_up(path);
            }
            Ok(())
        })
    }

    /// Creates the repository, seeds its index from the user's and hashes the rest.
    pub(crate) async fn first_snapshot(
        &self,
        deadline: Instant,
    ) -> Result<Result<Snapshot, String>> {
        let user = find_user_repo(&self.git.work_tree, deadline).await;
        let sha256 = user.as_ref().is_some_and(|user| user.sha256);
        if !self.git.ensure(deadline, sha256).await? {
            return Ok(Err("git unavailable; shell snapshots disabled".to_owned()));
        }
        if self.oversized(deadline).await? {
            return Ok(Err(WORKSPACE_LIMIT.to_owned()));
        }
        let objects = user.as_ref().map(|user| user.common_dir.join("objects"));
        self.git.link_objects(objects.as_deref())?;
        let common = user.as_ref().map(|user| user.common_dir.as_path());
        let person = person_excludes(&self.git.work_tree, deadline).await;
        self.git
            .write_excludes(person.as_deref(), common, &EXCLUDES)?;
        self.git.clear_lock()?;
        if let Some(user) = user.filter(|user| !user.converts) {
            let index = user.git_dir.join("index");
            let small =
                fs::symlink_metadata(&index).is_ok_and(|info| info.len() <= MAX_SCAN_BYTES as u64);
            if small && !self.git.index_file().exists() {
                self.git.seed_index(&index)?;
                self.drop_converted(&user.git_dir, deadline).await?;
                self.drop_submodules(deadline).await?;
            }
        }
        let scan = match self.scan(deadline, true).await? {
            Ok(scan) => scan,
            Err(reason) => {
                // The index is only a cache: a broken one is made anew by the next try.
                if reason == UNLISTABLE {
                    crate::objects::remove_if_there(&self.git.index_file())?;
                }
                return Ok(Err(reason));
            }
        };
        match self.update(scan, deadline, &[]).await? {
            Ok(sorted) => self.tree_of_setup(deadline, sorted.stale).await,
            Err(reason) => Ok(Err(reason)),
        }
    }

    async fn oversized(&self, deadline: Instant) -> Result<bool> {
        let call = Call::until(deadline);
        let out = self.git.run(&["count-objects", "-v"], call).await?;
        let kib = out
            .text()
            .lines()
            .find_map(|line| line.strip_prefix("size: ")?.trim().parse::<u64>().ok());
        Ok(out.code == 0
            && kib.is_some_and(|kib| kib.saturating_mul(1024) > self.limits.max_shadow_bytes))
    }

    /// A copied index entry is a valid cache only when git stored the file byte for byte. Entries
    /// that the user's attributes convert (line endings, LFS and other filters) are hashed raw.
    async fn drop_converted(&self, user_git_dir: &Path, deadline: Instant) -> Result<()> {
        let bounded = |input| Call {
            input,
            max_output: Some(MAX_SCAN_BYTES),
            ..Call::until(deadline)
        };
        let listed = self.git.run(&["ls-files", "-z"], bounded(None)).await?;
        if listed.code != 0 || listed.truncated {
            return Ok(());
        }
        let user_git_dir = user_git_dir.to_string_lossy();
        let args = [
            "--git-dir",
            &user_git_dir,
            "check-attr",
            "-z",
            "--stdin",
            "text",
            "eol",
            "filter",
            "ident",
            "working-tree-encoding",
        ];
        let call = bounded(Some(listed.stdout.clone()));
        let attributes = self.git.run(&args, call).await?;
        let converted = if attributes.code == 0 {
            attributed_paths(&attributes.stdout)
        } else {
            nul_list(&listed.stdout)
        };
        self.force_remove_until(&converted, deadline).await
    }

    async fn force_remove_until(&self, paths: &[String], deadline: Instant) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let call = Call {
            input: Some(nul_input(paths)),
            ..Call::until(deadline)
        };
        let args = ["update-index", "--force-remove", "-z", "--stdin"];
        self.git.run(&args, call).await?;
        self.state().index_changed();
        Ok(())
    }
}
