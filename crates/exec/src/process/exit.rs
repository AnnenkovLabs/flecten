use std::process::ExitStatus;

/// How a process ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessExit {
    /// 128 and the number of the signal for a process that a signal ended, as shells tell it.
    pub code: Option<i32>,
    /// Name of the signal, such as `SIGTERM`.
    pub signal: Option<String>,
}

impl From<ExitStatus> for ProcessExit {
    #[cfg(unix)]
    fn from(status: ExitStatus) -> Self {
        let signal = std::os::unix::process::ExitStatusExt::signal(&status);
        Self {
            code: status.code().or(signal.map(|number| 128 + number)),
            signal: signal.map(signal_name),
        }
    }

    #[cfg(not(unix))]
    fn from(status: ExitStatus) -> Self {
        Self {
            code: status.code(),
            signal: None,
        }
    }
}

#[cfg(unix)]
fn signal_name(number: i32) -> String {
    use rustix::process::Signal;

    let known = [
        (Signal::HUP, "SIGHUP"),
        (Signal::INT, "SIGINT"),
        (Signal::QUIT, "SIGQUIT"),
        (Signal::ILL, "SIGILL"),
        (Signal::TRAP, "SIGTRAP"),
        (Signal::ABORT, "SIGABRT"),
        (Signal::BUS, "SIGBUS"),
        (Signal::FPE, "SIGFPE"),
        (Signal::KILL, "SIGKILL"),
        (Signal::USR1, "SIGUSR1"),
        (Signal::SEGV, "SIGSEGV"),
        (Signal::USR2, "SIGUSR2"),
        (Signal::PIPE, "SIGPIPE"),
        (Signal::ALARM, "SIGALRM"),
        (Signal::TERM, "SIGTERM"),
        (Signal::XCPU, "SIGXCPU"),
        (Signal::XFSZ, "SIGXFSZ"),
        (Signal::VTALARM, "SIGVTALRM"),
        (Signal::PROF, "SIGPROF"),
        (Signal::IO, "SIGIO"),
        (Signal::SYS, "SIGSYS"),
    ];
    known
        .iter()
        .find(|(signal, _)| signal.as_raw() == number)
        .map_or_else(
            || format!("signal {number}"),
            |(_, name)| (*name).to_owned(),
        )
}

#[cfg(all(test, unix))]
mod tests {
    use super::ProcessExit;
    use std::process::Command;

    #[test]
    fn names_the_signal_and_gives_the_code_of_a_shell() {
        let run = |script: &str| {
            let status = Command::new("sh").args(["-c", script]).status().unwrap();
            ProcessExit::from(status)
        };
        assert_eq!(
            run("kill -9 $$"),
            ProcessExit {
                code: Some(137),
                signal: Some("SIGKILL".to_owned())
            }
        );
        assert_eq!(
            run("exit 3"),
            ProcessExit {
                code: Some(3),
                signal: None
            }
        );
    }
}
