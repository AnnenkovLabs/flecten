//! Repositories inside the workspace. Git lists one as a single name with a slash at the end, until
//! the index holds a file of it: from then on it is a folder like any other.

use std::collections::HashSet;
use std::fs;

use fl_base::Result;
use tokio::time::Instant;

use crate::formats::{nul_input, nul_list};
use crate::shadow_git::Call;
use crate::snapshots::Inner;

/// The part of the limits that repositories inside may use up, so that a folder full of clones does
/// not cost the workspace its snapshots.
const SHARE: usize = 4;

impl Inner {
    /// Replaces the names of the repositories inside with their files. One that is too large stays
    /// a name, which no snapshot covers.
    pub(crate) async fn open_nested(
        &self,
        paths: Vec<String>,
        deadline: Instant,
    ) -> Result<Vec<String>> {
        let (mut nested, mut files): (Vec<_>, Vec<_>) =
            paths.into_iter().partition(|path| path.ends_with('/'));
        let mut room = self.limits.max_paths / SHARE;
        let mut bytes = self.limits.max_capture_bytes / SHARE as u64;
        while let Some(name) = nested.pop() {
            if self.state().too_large.contains(&name) {
                files.push(name);
                continue;
            }
            let folder = self.git.work_tree.join(&name);
            let call = Call {
                max_output: Some(room.saturating_mul(256)),
                ..Call::until(deadline)
            };
            let out = self.git.files_inside(&folder, call).await?;
            let inside = nul_list(&out.stdout);
            let size = inside
                .iter()
                .filter_map(|path| fs::symlink_metadata(folder.join(path)).ok())
                .map(|info| info.len())
                .sum::<u64>();
            if out.code != 0 || out.truncated || inside.len() > room || size > bytes {
                if !out.timed_out {
                    self.state().too_large.insert(name.clone());
                }
                files.push(name);
                continue;
            }
            room -= inside.len();
            bytes -= size;
            for path in inside {
                let path = format!("{name}{path}");
                if path.ends_with('/') {
                    nested.push(path);
                } else {
                    files.push(path);
                }
            }
        }
        Ok(files)
    }

    /// A submodule in the index of the user is one entry too; without it git lists its files.
    pub(crate) async fn drop_submodules(&self, deadline: Instant) -> Result<()> {
        let args = ["ls-files", "--stage", "-z"];
        let out = self.git.run(&args, Call::until(deadline)).await?;
        let links: HashSet<String> = nul_list(&out.stdout)
            .iter()
            .filter(|line| line.starts_with("160000 "))
            .filter_map(|line| Some(line.split_once('\t')?.1.to_owned()))
            .collect();
        if links.is_empty() {
            return Ok(());
        }
        let call = Call {
            input: Some(nul_input(&links.into_iter().collect::<Vec<_>>())),
            ..Call::until(deadline)
        };
        let args = ["update-index", "--force-remove", "-z", "--stdin"];
        self.git.run(&args, call).await.map(drop)
    }
}
