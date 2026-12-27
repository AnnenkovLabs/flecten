/// What the processes of one command use together.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessUsage {
    pub count: usize,
    /// Resident memory.
    pub memory_bytes: u64,
    /// Ports that listen, and local ports of UDP sockets.
    pub ports: Vec<u16>,
}

/// Reads the usage of the command whose first process is `root`; see `kill_process_tree`.
#[cfg(unix)]
pub(super) fn read(
    root: u32,
    isolated: bool,
) -> fl_base::BoxFuture<'static, fl_base::Result<ProcessUsage>> {
    fl_base::task::blocking(
        "process usage",
        Box::new(move || {
            let all = super::tree::list();
            let pids = super::tree::collect(root, isolated, &all);
            #[cfg(target_os = "linux")]
            return Ok(linux::usage(&pids));
            #[cfg(not(target_os = "linux"))]
            return Ok(super::native::usage(&pids, &all));
        }),
    )
}

#[cfg(windows)]
pub(super) fn read(
    root: u32,
    _isolated: bool,
) -> fl_base::BoxFuture<'static, fl_base::Result<ProcessUsage>> {
    Box::pin(async move {
        let snapshot = super::windows::shared_snapshot().await?;
        let pids = super::tree::ids(root, false, &snapshot.processes, &[]);
        Ok(snapshot.usage(&pids))
    })
}

#[cfg(target_os = "linux")]
pub(super) mod linux {
    use std::collections::HashSet;
    use std::fs;

    use super::ProcessUsage;
    use crate::process::tree::numbered;

    pub(in crate::process) fn usage(pids: &[u32]) -> ProcessUsage {
        ProcessUsage {
            count: pids.len(),
            memory_bytes: memory(pids),
            ports: ports(pids),
        }
    }

    /// Resident memory. A shared page counts in every process that maps it, so a sum that could
    /// reach a limit is taken again by shares, which the kernel is slower to tell.
    fn memory(pids: &[u32]) -> u64 {
        const WORTH_A_SECOND_LOOK: u64 = 1024 * 1024 * 1024;
        let sum: u64 = pids.iter().map(|&pid| resident(pid)).sum();
        if sum < WORTH_A_SECOND_LOOK {
            return sum;
        }
        let share = |&pid: &u32| proportional(pid).unwrap_or_else(|| resident(pid));
        pids.iter().map(share).sum()
    }

    fn proportional(pid: u32) -> Option<u64> {
        let rollup = fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok()?;
        let line = rollup.lines().find_map(|line| line.strip_prefix("Pss:"))?;
        let kilobytes: u64 = line.split_whitespace().next()?.parse().ok()?;
        Some(kilobytes * 1024)
    }

    fn resident(pid: u32) -> u64 {
        let pages = fs::read_to_string(format!("/proc/{pid}/statm"))
            .ok()
            .and_then(|statm| statm.split(' ').nth(1)?.parse::<u64>().ok());
        pages.unwrap_or(0) * rustix::param::page_size() as u64
    }

    fn ports(pids: &[u32]) -> Vec<u16> {
        let sockets: HashSet<String> = pids.iter().flat_map(|&pid| sockets(pid)).collect();
        if sockets.is_empty() {
            return Vec::new();
        }
        let tables = [
            ("tcp", true),
            ("tcp6", true),
            ("udp", false),
            ("udp6", false),
        ];
        tables
            .iter()
            .flat_map(|(table, listening)| {
                let table = fs::read_to_string(format!("/proc/net/{table}")).unwrap_or_default();
                parse_ports(&table, &sockets, *listening)
            })
            .collect()
    }

    /// Inode numbers of the sockets a process has open.
    fn sockets(pid: u32) -> Vec<String> {
        numbered(&format!("/proc/{pid}/fd"))
            .into_iter()
            .filter_map(|descriptor| {
                let target = fs::read_link(format!("/proc/{pid}/fd/{descriptor}")).ok()?;
                let inode = target
                    .to_str()?
                    .strip_prefix("socket:[")?
                    .strip_suffix(']')?;
                Some(inode.to_owned())
            })
            .collect()
    }

    fn parse_ports(table: &str, sockets: &HashSet<String>, only_listening: bool) -> Vec<u16> {
        const LISTENING: &str = "0A";
        table
            .lines()
            .skip(1)
            .filter_map(|line| {
                let fields: Vec<&str> = line.split_ascii_whitespace().collect();
                let (local, state, inode) = (fields.get(1)?, fields.get(3)?, fields.get(9)?);
                if (only_listening && *state != LISTENING) || !sockets.contains(*inode) {
                    return None;
                }
                let port = u16::from_str_radix(local.rsplit_once(':')?.1, 16).ok()?;
                (port > 0).then_some(port)
            })
            .collect()
    }

    /// Processes and threads of this user, which is what the kernel counts against its limit.
    pub(in crate::process) fn count_user_processes() -> u64 {
        let user = rustix::process::getuid().as_raw();
        numbered("/proc")
            .into_iter()
            .filter_map(|pid| {
                let status = fs::read(format!("/proc/{pid}/status")).ok()?;
                threads_of(&String::from_utf8_lossy(&status), user)
            })
            .sum()
    }

    fn threads_of(status: &str, user: u32) -> Option<u64> {
        let field = |name: &str| {
            let value = status.lines().find_map(|line| line.strip_prefix(name))?;
            value.split_ascii_whitespace().next()?.parse::<u64>().ok()
        };
        (field("Uid:")? == u64::from(user))
            .then(|| field("Threads:"))
            .flatten()
    }

    #[cfg(test)]
    mod tests {
        use super::{count_user_processes, parse_ports, proportional, threads_of, usage};
        use std::collections::HashSet;

        const TABLE: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
            0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 111 1\n\
            1: 0100007F:1F91 0100007F:1F90 01 00000000:00000000 00:00000000 00000000  1000        0 112 1\n\
            2: 0100007F:1F92 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 113 1\n";

        #[test]
        fn takes_listening_ports_of_the_given_sockets() {
            let sockets = HashSet::from(["111".to_owned(), "112".to_owned()]);
            assert_eq!(parse_ports(TABLE, &sockets, true), [8080]);
            assert_eq!(parse_ports(TABLE, &sockets, false), [8080, 8081]);
        }

        #[test]
        fn counts_threads_of_one_user() {
            let status = "Name:\tx\nUid:\t1000\t0\t0\t0\nThreads:\t7\n";
            assert_eq!(threads_of(status, 1000), Some(7));
            assert_eq!(threads_of(status, 0), None);
            assert!(count_user_processes() > 0);
        }

        #[test]
        fn sees_the_memory_and_the_port_of_this_process() {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let usage = usage(&[std::process::id()]);
            assert_eq!(usage.count, 1);
            assert!(usage.memory_bytes > 1024 * 1024);
            assert!(proportional(std::process::id()).is_some_and(|bytes| bytes > 0));
            assert!(usage.ports.contains(&port));
        }
    }
}
