//! One map per workspace for the whole process. It stays byte identical between runs, so a file the
//! last turn created does not rewrite the cached prompt prefix of every open chat.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use fl_base::BoxFuture;
use fl_ports::CodeSymbols;
use tokio::sync::OnceCell;

use super::{RepoMapOptions, build_startup_repo_map};

const TTL_MS: i64 = 10 * 60_000;
const MAX_SNAPSHOTS: usize = 64;

#[derive(Default)]
struct Snapshot {
    /// The text and when it was built.
    text: OnceCell<(Option<String>, i64)>,
    refreshing: bool,
}

type Snapshots = HashMap<PathBuf, Arc<Snapshot>>;

static SNAPSHOTS: LazyLock<Mutex<Snapshots>> = LazyLock::new(Mutex::default);

fn snapshots() -> MutexGuard<'static, Snapshots> {
    SNAPSHOTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The map of `cwd`. One older than ten minutes is rebuilt in the background for the next run.
pub fn startup_repo_map(
    cwd: &Path,
    symbols: Option<Arc<dyn CodeSymbols>>,
    now_ms: i64,
) -> BoxFuture<'static, Option<String>> {
    let cwd = cwd.to_owned();
    Box::pin(async move {
        let current = {
            let mut all = snapshots();
            if !all.contains_key(&cwd) && all.len() >= MAX_SNAPSHOTS {
                all.clear();
            }
            all.entry(cwd.clone()).or_default().clone()
        };
        let build = || build_startup_repo_map(&cwd, symbols.clone(), RepoMapOptions::default());
        let (text, built_at) = current
            .text
            .get_or_init(|| async { (build().await, now_ms) })
            .await
            .clone();
        if now_ms - built_at >= TTL_MS && claim_refresh(&cwd) {
            let fresh = build();
            let cwd = cwd.clone();
            fl_base::task::spawn(
                "repository map refresh",
                Box::pin(async move {
                    let text = fresh.await;
                    let snapshot = Snapshot {
                        text: OnceCell::new_with(Some((text, fl_base::time::now_ms()))),
                        refreshing: false,
                    };
                    snapshots().insert(cwd, Arc::new(snapshot));
                }),
            );
        }
        text
    })
}

/// True for the one caller that should rebuild.
fn claim_refresh(cwd: &Path) -> bool {
    let mut all = snapshots();
    let Some(current) = all.get_mut(cwd) else {
        return false;
    };
    if current.refreshing {
        return false;
    }
    *current = Arc::new(Snapshot {
        text: current.text.clone(),
        refreshing: true,
    });
    true
}
