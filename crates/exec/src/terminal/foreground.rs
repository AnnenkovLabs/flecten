//! Who holds a terminal, and whether that program waits for the keyboard.

/// Whether something other than the shell holds its terminal. Nothing where that cannot be told,
/// as on Windows or for a shell that is gone; do not type into the terminal then.
pub fn program_running(shell: u32) -> Option<bool> {
    let (group, foreground) = groups(shell)?;
    Some(group != foreground)
}

/// The process group of a process and the group that holds its terminal.
#[cfg(target_os = "linux")]
fn groups(pid: u32) -> Option<(u32, u32)> {
    let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
    parse_groups(&String::from_utf8_lossy(&stat))
}

#[cfg(target_os = "macos")]
fn groups(pid: u32) -> Option<(u32, u32)> {
    let pid = pid.to_string();
    let args = ["-o", "pgid=,tpgid=", "-p", pid.as_str()];
    let limit = std::time::Duration::from_secs(2);
    let output = crate::process::tool_output("/bin/ps", &args, limit)?;
    let mut fields = output.split_ascii_whitespace();
    let mut number = || fields.next()?.parse().ok().filter(|&id| id > 0);
    Some((number()?, number()?))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn groups(_pid: u32) -> Option<(u32, u32)> {
    None
}

/// Fields 5 and 8 of `/proc/<pid>/stat`; the name before them can hold spaces and parentheses.
#[cfg(any(target_os = "linux", test))]
fn parse_groups(stat: &str) -> Option<(u32, u32)> {
    let mut fields = stat[stat.rfind(')')? + 1..].split_ascii_whitespace();
    let group = fields.nth(2)?.parse().ok()?;
    let foreground = fields.nth(2)?.parse().ok().filter(|&id| id > 0)?;
    Some((group, foreground))
}

/// The shell of a terminal, below the processes of `bwrap` that confine it.
#[cfg(target_os = "linux")]
fn confined_shell(mut pid: u32) -> u32 {
    let confines = |pid| {
        std::fs::read_to_string(format!("/proc/{pid}/comm"))
            .is_ok_and(|name| name.trim() == "bwrap")
    };
    while confines(pid)
        && let Some(&child) = children(pid).first()
    {
        pid = child;
    }
    pid
}

/// Whether the command in the terminal of `root` is blocked reading the keyboard. The shell at its
/// own prompt does not count: the leader of the foreground group and the children of the shell do.
#[cfg(target_os = "linux")]
pub(super) fn waits_for_input(root: u32) -> bool {
    let shell = confined_shell(root);
    let Some((_, foreground)) = groups(shell) else {
        return false;
    };
    let mut candidates = children(shell);
    if foreground != shell {
        candidates.push(foreground);
    }
    candidates
        .into_iter()
        .any(|pid| groups(pid).is_some_and(|(group, _)| group == foreground) && reads_terminal(pid))
}

#[cfg(not(target_os = "linux"))]
pub(super) fn waits_for_input(_root: u32) -> bool {
    false
}

#[cfg(target_os = "linux")]
fn children(pid: u32) -> Vec<u32> {
    crate::process::numbered(&format!("/proc/{pid}/task"))
        .into_iter()
        .filter_map(|thread| {
            std::fs::read_to_string(format!("/proc/{pid}/task/{thread}/children")).ok()
        })
        .flat_map(|children| {
            children
                .split_ascii_whitespace()
                .filter_map(|child| child.parse().ok())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// `read` and `splice`, which is how `cat` of GNU reads.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const READ_CALLS: [&str; 2] = ["0", "275"];
#[cfg(all(target_os = "linux", not(target_arch = "x86_64")))]
const READ_CALLS: [&str; 2] = ["63", "76"];

/// Whether a process sleeps in a read of a terminal. Waits of `poll`, `select` and `epoll` are the
/// idle state of programs and do not count.
#[cfg(target_os = "linux")]
fn reads_terminal(pid: u32) -> bool {
    let read = |name: &str| {
        let text = std::fs::read_to_string(format!("/proc/{pid}/{name}")).ok()?;
        Some(text.trim().to_owned()).filter(|text| !text.is_empty())
    };
    let Some(channel) = read("wchan").filter(|name| name == "n_tty_read" || name == "wait_woken")
    else {
        return false;
    };
    let Some(call) = read("syscall") else {
        // Only this wait channel belongs to terminals alone.
        return channel == "n_tty_read";
    };
    let mut fields = call.split(' ');
    let is_read = fields
        .next()
        .is_some_and(|number| READ_CALLS.contains(&number));
    let descriptor = fields
        .next()
        .and_then(|field| u32::from_str_radix(field.trim_start_matches("0x"), 16).ok());
    let (true, Some(descriptor)) = (is_read, descriptor) else {
        return false;
    };
    std::fs::read_link(format!("/proc/{pid}/fd/{descriptor}")).is_ok_and(|target| {
        let target = target.to_string_lossy();
        target.starts_with("/dev/pts/") || target.starts_with("/dev/tty")
    })
}

#[cfg(test)]
mod tests {
    use super::{parse_groups, program_running, waits_for_input};

    #[test]
    fn reads_the_groups_after_a_name_with_parentheses() {
        let stat = "123 (my (odd) shell) S 1 123 123 34816 456 4194560";
        assert_eq!(parse_groups(stat), Some((123, 456)));
        assert_eq!(parse_groups("1 (x) S 1 1 1 0 -1 0"), None);
        assert_eq!(parse_groups("garbage"), None);
    }

    #[test]
    fn a_process_that_is_gone_tells_nothing() {
        assert_eq!(program_running(999_999_999), None);
        assert!(!waits_for_input(999_999_999));
    }
}
