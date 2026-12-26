use fl_ports::TerminalLimits;

use super::{CommandLine, ProcessUsage};

/// Room above the processes the user already has: the exact limit of the command is kept by
/// `ResourceMonitor`, and this one only stops a fork bomb between two looks.
pub fn process_limit_allowance(max_processes: u32) -> u64 {
    (u64::from(max_processes) * 2).max(128) + 64
}

/// The command under a process limit of the kernel, where `prlimit` is installed.
// ponytail: RLIMIT_NPROC counts all processes of the user, and RLIMIT_AS would break the huge
// address reservations of V8 and WebAssembly. pids.max and memory.max of cgroups v2 or job objects
// of Windows would give exact limits in the kernel.
#[cfg(target_os = "linux")]
pub fn with_resource_limits(command: CommandLine, limits: &TerminalLimits) -> CommandLine {
    let Some(prlimit) = fl_base::env::which("prlimit").filter(|_| limits.max_processes > 0) else {
        return command;
    };
    let processes =
        super::usage::linux::count_user_processes() + process_limit_allowance(limits.max_processes);
    command.launched_by(
        prlimit.to_string_lossy(),
        vec![format!("--nproc={processes}"), "--".to_owned()],
    )
}

#[cfg(not(target_os = "linux"))]
pub fn with_resource_limits(command: CommandLine, _limits: &TerminalLimits) -> CommandLine {
    command
}

fn megabytes(bytes: u64) -> u64 {
    const MEGABYTE: u64 = 1024 * 1024;
    (bytes + MEGABYTE / 2) / MEGABYTE
}

/// Which limit the usage breaks, as a sentence for the user and the model.
pub fn resource_limit_violation(usage: &ProcessUsage, limits: &TerminalLimits) -> Option<String> {
    let max = u64::from(limits.max_processes);
    if max > 0 && usage.count as u64 > max {
        return Some(format!(
            "Resource limit exceeded: process count {} is above {max}",
            usage.count
        ));
    }
    if limits.max_memory_bytes > 0 && usage.memory_bytes > limits.max_memory_bytes {
        return Some(format!(
            "Resource limit exceeded: memory {} MB is above {} MB",
            megabytes(usage.memory_bytes),
            megabytes(limits.max_memory_bytes)
        ));
    }
    let allowed = limits.ports?;
    usage
        .ports
        .iter()
        .find(|&&port| port < allowed.min || port > allowed.max)
        .map(|port| {
            format!(
                "Resource limit exceeded: port {port} is outside {}-{}",
                allowed.min, allowed.max
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fl_ports::TerminalPorts;

    #[test]
    fn names_the_first_broken_limit() {
        let limits = TerminalLimits {
            max_processes: 2,
            max_memory_bytes: 10 * 1024 * 1024,
            ports: Some(TerminalPorts {
                min: 3000,
                max: 4000,
            }),
        };
        let usage = |count, memory_bytes, ports: &[u16]| ProcessUsage {
            count,
            memory_bytes,
            ports: ports.to_vec(),
        };
        let violation = |usage| resource_limit_violation(&usage, &limits);
        assert_eq!(violation(usage(2, 10 * 1024 * 1024, &[3000, 4000])), None);
        assert_eq!(
            violation(usage(3, 0, &[])).unwrap(),
            "Resource limit exceeded: process count 3 is above 2"
        );
        assert_eq!(
            violation(usage(1, 12 * 1024 * 1024, &[80])).unwrap(),
            "Resource limit exceeded: memory 12 MB is above 10 MB"
        );
        assert_eq!(
            violation(usage(1, 0, &[3000, 80])).unwrap(),
            "Resource limit exceeded: port 80 is outside 3000-4000"
        );
        let open = TerminalLimits {
            ports: None,
            ..limits
        };
        assert_eq!(resource_limit_violation(&usage(1, 0, &[80]), &open), None);
    }

    #[test]
    fn leaves_room_above_the_processes_of_the_user() {
        assert_eq!(process_limit_allowance(1), 192);
        assert_eq!(process_limit_allowance(100), 264);
    }
}
