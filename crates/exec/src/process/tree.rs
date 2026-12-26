use std::collections::HashSet;

use fl_ports::KillSignal;

use super::{ProcessEntry, scope};

/// Every process of the system that this one may see.
#[cfg(target_os = "linux")]
pub(crate) fn list() -> Vec<ProcessEntry> {
    numbered("/proc").into_iter().filter_map(read).collect()
}

#[cfg(all(unix, not(target_os = "linux")))]
pub(crate) fn list() -> Vec<ProcessEntry> {
    super::native::list()
}

/// The entries of a `/proc` folder that are numbers: processes, threads or descriptors.
#[cfg(target_os = "linux")]
pub(crate) fn numbered(folder: &str) -> Vec<u32> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .collect()
}

#[cfg(target_os = "linux")]
fn read(pid: u32) -> Option<ProcessEntry> {
    let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
    parse_stat(pid, &String::from_utf8_lossy(&stat))
}

/// The name of a process can hold spaces and parentheses, so the fields count from its last one.
#[cfg(any(target_os = "linux", test))]
fn parse_stat(pid: u32, stat: &str) -> Option<ProcessEntry> {
    let mut fields = stat[stat.rfind(')')? + 1..].split_ascii_whitespace();
    let parent = fields.nth(1)?.parse().ok()?;
    let session = fields.nth(1)?.parse().ok()?;
    let started = fields.nth(15)?.parse().ok()?;
    Some(ProcessEntry {
        pid,
        parent,
        session,
        started,
        memory_bytes: 0,
    })
}

/// The processes of the command whose first process is `root`. `isolated` says that it leads its
/// own session.
#[cfg(unix)]
pub(super) fn collect(root: u32, isolated: bool, all: &[ProcessEntry]) -> Vec<u32> {
    ids(root, isolated, all, &scope::members(root, all))
}

/// A child can lead its own session, yet its parent still puts it into this tree, so membership in
/// the session never replaces the walk from parent to child.
pub(super) fn ids(root: u32, isolated: bool, all: &[ProcessEntry], scoped: &[u32]) -> Vec<u32> {
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    let own = all
        .iter()
        .filter(|entry| isolated && entry.session == root)
        .map(|entry| entry.pid);
    for pid in [root].into_iter().chain(scoped.iter().copied()).chain(own) {
        if seen.insert(pid) {
            found.push(pid);
        }
    }
    let mut grew = true;
    while grew {
        grew = false;
        for entry in all {
            if seen.contains(&entry.parent) && seen.insert(entry.pid) {
                found.push(entry.pid);
                grew = true;
            }
        }
    }
    found.retain(|&pid| pid != std::process::id());
    found
}

/// Signals every process that the command started by `root` left, children first, and then its
/// group. `isolated` says that `root` leads its own session. After `Kill` its scope is forgotten.
#[cfg(unix)]
pub fn kill_process_tree(root: u32, signal: KillSignal, isolated: bool) {
    use rustix::process::{Pid, Signal, kill_process, kill_process_group};

    let number = match signal {
        KillSignal::Interrupt => Signal::INT,
        KillSignal::Terminate => Signal::TERM,
        KillSignal::Kill => Signal::KILL,
    };
    let pid = |id: u32| Pid::from_raw(i32::try_from(id).ok()?);
    let send = |ids: &[u32], signal| {
        for id in ids.iter().rev() {
            if let Some(pid) = pid(*id) {
                // A process that ended meanwhile is what the signal is for.
                let _ = kill_process(pid, signal);
            }
        }
    };
    let mut found = Vec::new();
    // Between the look and the end a process can start another one, but not once it is stopped.
    for _ in 0..10 {
        let all = list();
        let known = found.len();
        for id in collect(root, isolated, &all) {
            if !found.contains(&id) && all.iter().any(|entry| entry.pid == id) {
                found.push(id);
            }
        }
        if signal != KillSignal::Kill || found.len() == known {
            break;
        }
        send(&found[known..], Signal::STOP);
    }
    send(&found, number);
    if let Some(group) = pid(root) {
        let _ = kill_process_group(group, number);
    }
    if signal == KillSignal::Kill {
        scope::release(root);
    }
}

#[cfg(windows)]
pub fn kill_process_tree(root: u32, signal: KillSignal, _isolated: bool) {
    let program = super::windows::system_root().map_or_else(
        || "taskkill.exe".to_owned(),
        |root| format!("{root}\\System32\\taskkill.exe"),
    );
    let id = root.to_string();
    let mut args = vec!["/PID", id.as_str(), "/T"];
    if signal == KillSignal::Kill {
        args.push("/F");
    }
    super::native::tool_output(&program, &args, std::time::Duration::from_secs(2));
    if signal == KillSignal::Kill {
        scope::release(root);
    }
}

#[cfg(test)]
mod tests {
    use super::{ProcessEntry, ids, parse_stat};

    fn entry(pid: u32, parent: u32, session: u32) -> ProcessEntry {
        ProcessEntry {
            pid,
            parent,
            session,
            started: 0,
            memory_bytes: 0,
        }
    }

    #[test]
    fn the_name_of_a_process_does_not_shift_its_fields() {
        let rest = (5..=30)
            .map(|field| field.to_string())
            .collect::<Vec<_>>()
            .join(" ");
        let stat = parse_stat(12, &format!("12 (a) b (c d) S 4 {rest}"));
        let expected = ProcessEntry {
            started: 22,
            ..entry(12, 4, 6)
        };
        assert_eq!(stat, Some(expected));
        assert_eq!(parse_stat(12, "12 (a) S 1"), None);
    }

    #[test]
    fn finds_children_in_other_sessions_and_orphans_of_the_scope() {
        let all = [
            entry(13, 12, 13),
            entry(12, 10, 12),
            entry(10, 1, 10),
            entry(11, 1, 10),
            entry(20, 1, 20),
            entry(21, 20, 21),
            entry(30, 1, 30),
        ];
        assert_eq!(ids(10, true, &all, &[20]), [10, 20, 11, 12, 21, 13]);
        assert_eq!(ids(10, false, &all, &[]), [10, 12, 13]);
    }

    #[test]
    fn never_names_this_process() {
        let own = std::process::id();
        let all = [entry(own, 10, 10), entry(own + 1, own, 10)];
        assert!(!ids(10, true, &all, &[]).contains(&own));
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn nothing_started_during_the_end_stays() {
        let mark = fl_base::hash::uuid();
        for _ in 0..20 {
            let mut child = std::process::Command::new("sh")
                // A shell that ended before the look would leave no trace of its children.
                .args(["-c", "for i in $(seq 200); do sleep 30 & done; wait"])
                .env("MARK", &mark)
                .spawn()
                .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(5));
            super::kill_process_tree(child.id(), fl_ports::KillSignal::Kill, false);
            child.wait().unwrap();
        }
        let running = || {
            let mut left = super::list();
            left.retain(|entry| {
                std::fs::read(format!("/proc/{}/environ", entry.pid))
                    .is_ok_and(|text| String::from_utf8_lossy(&text).contains(&mark))
            });
            left
        };
        // Those that got the signal may need a moment on a busy computer.
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !running().is_empty() && std::time::Instant::now() < limit {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let left = running();
        for entry in &left {
            super::kill_process_tree(entry.pid, fl_ports::KillSignal::Kill, false);
        }
        assert_eq!(left, []);
    }
}
