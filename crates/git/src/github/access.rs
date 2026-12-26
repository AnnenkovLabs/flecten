//! Whether pull requests work for a remote, remembered for a moment.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result, paths};
use fl_proto_services::git::GitHubAccess;
use tokio::sync::OnceCell;
use tokio::time::Instant;

use crate::git::{Binary, RunOptions, run};

type Cell = Arc<OnceCell<(GitHubAccess, Instant)>>;

static ANSWERS: LazyLock<Mutex<HashMap<String, Cell>>> = LazyLock::new(Default::default);

fn cell(key: String) -> Cell {
    let mut answers = ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);
    let cell = answers.entry(key).or_default();
    if cell
        .get()
        .is_some_and(|(_, expires)| *expires <= Instant::now())
    {
        *cell = Cell::default();
    }
    Arc::clone(cell)
}

async fn ask(host: &str, cwd: &Path) -> (GitHubAccess, Instant) {
    let options = RunOptions::default().timeout(Duration::from_secs(30));
    let args = ["auth", "status", "--hostname", host];
    let result = run(Binary::Gh, cwd, &args, &options).await;
    let value = match () {
        () if result.missing => GitHubAccess::NoGh,
        () if result.ok => GitHubAccess::Ready,
        () if host == "github.com" => GitHubAccess::SignedOut,
        () => GitHubAccess::OtherHost,
    };
    let keep = if value == GitHubAccess::Ready { 60 } else { 5 };
    (value, Instant::now() + Duration::from_secs(keep))
}

/// `host` is that of the selected remote, absent when it has none that could be GitHub.
pub fn access<'a>(
    host: Option<&'a str>,
    cwd: Option<&'a Path>,
    has_remote: bool,
    signal: &'a Abort,
) -> BoxFuture<'a, Result<GitHubAccess>> {
    Box::pin(async move {
        let Some(host) = host else {
            let none = if has_remote {
                GitHubAccess::OtherHost
            } else {
                GitHubAccess::NoRemote
            };
            return Ok(none);
        };
        let cwd = cwd.map_or_else(|| paths::resolve(Path::new(".")), Path::to_owned);
        let variables = ["PATH", "GH_CONFIG_DIR"].map(std::env::var_os);
        let cell = cell(format!("{host}\0{variables:?}"));
        let (value, _) = *cell.get_or_init(|| ask(host, &cwd)).await;
        signal.check()?;
        Ok(value)
    })
}
