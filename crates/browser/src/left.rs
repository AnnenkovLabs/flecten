//! The browsers that a helper leaves when it dies at once. Everywhere else a browser ends with the
//! pipe to its helper, but on macOS a Chrome without windows goes on as an application.

use std::process::Stdio;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::process::Command;

const LIMIT: Duration = Duration::from_secs(5);

/// A browser by its process and its whole command line, which names a folder of its own: the
/// system may give the number of the process to a program of the person.
type Browser = (u32, String);

#[derive(Default)]
pub(crate) struct Browsers(Mutex<Vec<Browser>>);

impl Browsers {
    /// Remembers the browsers that `helper` runs now.
    pub(crate) async fn note(&self, helper: u32) {
        let running = listing().await.into_iter();
        let own = running.filter(|(_, parent, _)| *parent == helper);
        self.set(own.map(|(id, _, line)| (id, line)).collect());
    }

    /// Those of a helper that has ended.
    pub(crate) fn take(&self) -> Vec<Browser> {
        self.set(Vec::new())
    }

    fn set(&self, browsers: Vec<Browser>) -> Vec<Browser> {
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::replace(&mut known, browsers)
    }
}

/// Ends those that still run, each with its whole process group.
pub(crate) async fn end(browsers: Vec<Browser>) {
    if browsers.is_empty() {
        return;
    }
    for (id, _, line) in listing().await {
        if browsers.contains(&(id, line)) {
            output("/bin/kill", &["-KILL", &format!("-{id}")]).await;
        }
    }
}

/// Every process with its parent and its command line.
async fn listing() -> Vec<(u32, u32, String)> {
    let table = output("/bin/ps", &["-axwwo", "pid=,ppid=,command="]).await;
    let row = |line: &str| {
        let (id, rest) = line.trim_start().split_once(' ')?;
        let (parent, line) = rest.trim_start().split_once(' ')?;
        Some((id.parse().ok()?, parent.parse().ok()?, line.to_owned()))
    };
    table.lines().filter_map(row).collect()
}

/// Nothing for a tool that fails or takes too long.
async fn output(program: &str, args: &[&str]) -> String {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null()).kill_on_drop(true);
    match tokio::time::timeout(LIMIT, command.output()).await {
        Ok(Ok(done)) => String::from_utf8_lossy(&done.stdout).into_owned(),
        _ => String::new(),
    }
}
