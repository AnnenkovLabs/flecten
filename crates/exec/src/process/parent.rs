use fl_ports::KillSignal;

/// The process that started this one. A closed input asks for an end in order: runs are stopped
/// and recorded as such. After a crash of the starter that would be wrong, for nobody asked: the
/// runs have to stay open in their journals, so that the next process finds them and goes on.
#[derive(Debug, Clone, Copy)]
pub struct Parent(Option<u32>);

impl Parent {
    /// To be called at the start: later the system may have given this process another parent.
    pub fn current() -> Self {
        #[cfg(unix)]
        let id = rustix::process::getppid();
        #[cfg(unix)]
        return Self(id.and_then(|id| u32::try_from(id.as_raw_nonzero().get()).ok()));
        #[cfg(not(unix))]
        Self(None)
    }

    /// Call it when the input has closed. If the parent died, this process ends at once, with all
    /// that it started and without another word in a journal.
    pub fn end_if_it_died(self) {
        if self.0.is_some_and(died) {
            super::kill_process_tree(std::process::id(), KillSignal::Kill, false);
            #[cfg(unix)]
            super::orphans::end_own();
            std::process::exit(1);
        }
    }
}

/// The pipes of a dying process close before its children get another parent, but by then the
/// system has marked it as exiting.
#[cfg(target_os = "linux")]
fn died(pid: u32) -> bool {
    const PF_EXITING: u32 = 0x4;
    let Ok(stat) = std::fs::read(format!("/proc/{pid}/stat")) else {
        return true;
    };
    let stat = String::from_utf8_lossy(&stat);
    let fields = stat
        .rfind(')')
        .map(|end| stat[end + 1..].split_ascii_whitespace());
    let flags = fields.and_then(|mut fields| fields.nth(6)?.parse::<u32>().ok());
    flags.is_some_and(|flags| flags & PF_EXITING != 0)
}

/// The pipes of a dying process close a moment before its children get another parent.
#[cfg(all(unix, not(target_os = "linux")))]
fn died(pid: u32) -> bool {
    const STEP: std::time::Duration = std::time::Duration::from_millis(5);
    (0..20).any(|_| {
        std::thread::sleep(STEP);
        Parent::current().0 != Some(pid)
    })
}

#[cfg(not(unix))]
fn died(_: u32) -> bool {
    false
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::process::{Command, Stdio};

    use super::*;

    #[test]
    fn a_parent_that_only_closed_the_input_is_alive() {
        assert!(!died(Parent::current().0.unwrap()));
        let mut child = Command::new("cat").stdin(Stdio::piped()).spawn().unwrap();
        assert!(!died(child.id()));
        // Nobody has taken its exit status yet, as with a parent that dies right now.
        child.kill().unwrap();
        while !died(child.id()) {
            std::thread::yield_now();
        }
        child.wait().unwrap();
        assert!(died(child.id()));
    }
}
