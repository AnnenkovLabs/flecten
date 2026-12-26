//! Says when the branch, index or refs of a repository change.

use std::path::{Path, PathBuf};
use std::time::Duration;

use fl_base::task;
use fl_base::watch::{Watcher, watch_path};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle;

use super::{RunOptions, git_dirs};

const QUIET: Duration = Duration::from_millis(250);

/// Watches until it is dropped.
pub struct GitWatch(JoinHandle<()>);

impl Drop for GitWatch {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn observe(
    path: &Path,
    recursive: bool,
    names: &'static [&'static str],
    changed: &UnboundedSender<()>,
) -> Option<Watcher> {
    let changed = changed.clone();
    let report = move |name: Option<String>| {
        let wanted = names.is_empty() || name.is_none_or(|name| names.contains(&name.as_str()));
        if wanted {
            let _ = changed.send(());
        }
    };
    watch_path(path, recursive, Box::new(report))
}

/// Calls `on_change` once the changes of a burst have settled.
pub fn watch_git(cwd: PathBuf, on_change: Box<dyn Fn() + Send>) -> GitWatch {
    let work = async move {
        let options = RunOptions::default();
        let Some(dirs) = git_dirs(&cwd, &options).await else {
            return;
        };
        let (changed, mut changes) = unbounded_channel();
        let linked = dirs.dir != dirs.common;
        let mut watches = vec![
            observe(
                &dirs.dir,
                false,
                &["HEAD", "index", "packed-refs"],
                &changed,
            ),
            observe(&dirs.common.join("refs"), true, &[], &changed),
        ];
        if linked {
            watches.push(observe(&dirs.common, false, &["packed-refs"], &changed));
            watches.push(observe(&dirs.dir.join("refs"), true, &[], &changed));
        }
        drop(changed);
        while changes.recv().await.is_some() {
            while let Ok(Some(())) = tokio::time::timeout(QUIET, changes.recv()).await {}
            on_change();
        }
        drop(watches);
    };
    GitWatch(task::spawn("git watch", Box::pin(work)))
}
