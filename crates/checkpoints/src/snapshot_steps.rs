//! The git work behind one snapshot.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use fl_base::Result;
use tokio::time::Instant;

use crate::formats::{nul_input, nul_list};
use crate::shadow_git::Call;
use crate::snapshot_types::{CaptureRequest, Snapshot};
use crate::snapshots::{CLEANUP, Inner, TIME_LIMIT, WRITE_FAILED};

/// The cleaning runs beside the work, so it may take its time.
const SWEEP: Duration = Duration::from_secs(300);

impl Inner {
    pub(crate) async fn take(
        &self,
        request: &CaptureRequest,
        started: Instant,
    ) -> Result<Result<Snapshot, String>> {
        let deadline = request.deadline;
        let scan = match self.scan(deadline, false).await? {
            Ok(scan) => scan,
            Err(reason) => return Ok(Err(reason)),
        };
        let took = || started.elapsed().as_millis() as u64;
        if request.reuse_previous && request.include.is_empty() && scan.is_empty() {
            let state = self.state();
            let last = state.last.as_ref().filter(|last| {
                !state.dirty && last.forced.is_empty() && last.generation == state.generation
            });
            if let Some(last) = last {
                let mut snapshot = last.clone();
                snapshot.took_ms = took();
                return Ok(Ok(snapshot));
            }
        }
        let forced = if request.include.is_empty() {
            Vec::new()
        } else {
            let limit = self.limits.max_paths + 1;
            self.ignored_under(&request.include, deadline, limit)
                .await?
                .0
        };
        let updated = match self.update(scan, deadline, &forced).await? {
            Ok(updated) => updated,
            Err(reason) => {
                self.force_remove(&forced).await?;
                return Ok(Err(reason));
            }
        };
        let Some(tree) = self.write_tree(deadline).await? else {
            self.force_remove(&updated.forced).await?;
            return Ok(Err(WRITE_FAILED.to_owned()));
        };
        let snapshot = Snapshot {
            tree,
            stale: Arc::new(updated.stale),
            forced: updated.forced,
            took_ms: took(),
            generation: self.state().generation,
        };
        if snapshot.forced.is_empty() {
            self.state().last = Some(snapshot.clone());
        }
        Ok(Ok(snapshot))
    }

    pub(crate) async fn force_remove(&self, paths: &[String]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let call = Call {
            input: Some(nul_input(paths)),
            ..Call::until(Instant::now() + CLEANUP)
        };
        let args = ["update-index", "--force-remove", "-z", "--stdin"];
        self.git.run(&args, call).await?;
        self.state().index_changed();
        Ok(())
    }

    pub(crate) async fn ignored_under(
        &self,
        paths: &[String],
        deadline: Instant,
        limit: usize,
    ) -> Result<(Vec<String>, bool)> {
        let mut args = vec!["ls-files", "-z", "-o", "-i", "--exclude-standard", "--"];
        args.extend(paths.iter().map(String::as_str));
        let call = Call {
            max_output: Some(limit.saturating_mul(256)),
            ..Call::until(deadline)
        };
        let mut out = self.git.run(&args, call).await?;
        if out.timed_out {
            return Ok((Vec::new(), true));
        }
        if out.truncated {
            // The last name is cut.
            let end = out.stdout.iter().rposition(|byte| *byte == 0);
            out.stdout.truncate(end.unwrap_or(0));
        }
        let mut listed = nul_list(&out.stdout);
        listed.truncate(limit);
        Ok((listed, out.truncated || out.code != 0))
    }

    /// Removes what earlier commands left in the shadow repository and its index does not name. A
    /// day is longer than any command that still needs its first snapshot.
    pub(crate) async fn drop_old_objects(&self) -> Result<()> {
        let call = Call::until(Instant::now() + SWEEP);
        self.git.run(&["prune", "--expire=1.day.ago"], call).await?;
        Ok(())
    }

    /// The first index of the repository and its tree.
    pub(crate) async fn setup(&self) -> Result<(), String> {
        let deadline = Instant::now() + self.limits.setup;
        if self.limits.setup.is_zero() {
            return Err(TIME_LIMIT.to_owned());
        }
        let snapshot = self.first_snapshot(deadline).await;
        let snapshot = snapshot.map_err(|error| error.message)??;
        self.state().last = Some(snapshot);
        Ok(())
    }

    async fn write_tree(&self, deadline: Instant) -> Result<Option<String>> {
        {
            let state = self.state();
            if !state.dirty && state.tree.is_some() {
                return Ok(state.tree.clone());
            }
        }
        let call = Call::until(deadline);
        let out = self.git.run(&["write-tree", "--missing-ok"], call).await?;
        if out.code != 0 || out.timed_out {
            return Ok(None);
        }
        let tree = out.text().trim().to_owned();
        let mut state = self.state();
        state.tree = Some(tree.clone());
        state.dirty = false;
        Ok(Some(tree))
    }

    pub(crate) async fn tree_of_setup(
        &self,
        deadline: Instant,
        stale: HashMap<String, String>,
    ) -> Result<Result<Snapshot, String>> {
        let Some(tree) = self.write_tree(deadline).await? else {
            return Ok(Err(WRITE_FAILED.to_owned()));
        };
        Ok(Ok(Snapshot {
            tree,
            stale: Arc::new(stale),
            forced: Vec::new(),
            took_ms: 0,
            generation: self.state().generation,
        }))
    }
}
