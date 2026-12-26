//! What commands leave behind when their owner dies before it can end them.

use std::sync::LazyLock;

use super::ProcessEntry;
use super::scope::tokens;
use super::tree::{ids, list};

/// This process as an owner: its id, and its start, because the system gives an id out again.
pub(super) static SELF: LazyLock<String> = LazyLock::new(|| {
    let id = std::process::id();
    let own = list().into_iter().find(|entry| entry.pid == id);
    format!("{id}.{}", own.map_or(0, |entry| entry.started))
});

/// Kills what the commands of owners left that are gone: a crash gave them no time for it.
pub fn end_orphans() {
    end(&|owner, all| !all.iter().any(|entry| is(entry, owner)));
}

/// Kills everything the commands of this process still run, wherever it went.
pub(super) fn end_own() {
    end(&|owner, _| owner == *SELF);
}

fn is(entry: &ProcessEntry, owner: &str) -> bool {
    owner
        .strip_prefix(&entry.pid.to_string())
        .and_then(|rest| rest.strip_prefix('.'))
        .is_some_and(|started| started == entry.started.to_string())
}

fn end(ends: &dyn Fn(&str, &[ProcessEntry]) -> bool) {
    // A process can start another one between the look and the signal.
    for _ in 0..3 {
        let all = list();
        let mut found = tokens(&all)
            .into_iter()
            .filter(|(_, token)| owner(token).is_some_and(|owner| ends(owner, &all)))
            .map(|(pid, _)| pid);
        let Some(first) = found.next() else {
            return;
        };
        let scoped: Vec<u32> = found.collect();
        for pid in ids(first, false, &all, &scoped).into_iter().rev() {
            if let Some(pid) = i32::try_from(pid)
                .ok()
                .and_then(rustix::process::Pid::from_raw)
            {
                let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
            }
        }
    }
}

/// The owner in a token `id.start.nonce`.
fn owner(token: &str) -> Option<&str> {
    Some(token.rsplit_once('.')?.0)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::process::{Command, Stdio};

    use super::*;
    use crate::process::ProcessScope;

    /// A process that no walk from parent to child finds: its parent has ended.
    fn left_behind(token: &str) -> u32 {
        let output = Command::new("sh")
            .args(["-c", "setsid sleep 60 >/dev/null 2>&1 & echo $!"])
            .env("FLECTEN_PROCESS_SCOPE", token)
            .stderr(Stdio::null())
            .output()
            .unwrap();
        String::from_utf8(output.stdout)
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    }

    fn runs(pid: u32) -> bool {
        std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|line| !line.is_empty())
    }

    #[test]
    fn commands_end_with_an_owner_that_is_gone() {
        let own = ProcessScope::new();
        let kept = left_behind(own.variable().1);
        let lasting = left_behind(ProcessScope::lasting().variable().1);
        // The id of this process, given out before it started.
        let orphan = left_behind(&format!("{}.1.x", std::process::id()));
        end_orphans();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while runs(orphan) && std::time::Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert_eq!((runs(orphan), runs(kept)), (false, true));
        end_own();
        while runs(kept) && std::time::Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert_eq!((runs(kept), runs(lasting)), (false, true));
        let lasting = i32::try_from(lasting).unwrap();
        rustix::process::kill_process(
            rustix::process::Pid::from_raw(lasting).unwrap(),
            rustix::process::Signal::KILL,
        )
        .unwrap();
    }
}
