use tokio::process::Command;

/// Creation flag of a Windows process without a console window.
pub const HIDDEN_WINDOW: u32 = 0x0800_0000;

/// A program with its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandLine {
    pub program: String,
    pub args: Vec<String>,
    /// Windows hands the arguments over as they are: `cmd` parses its command string itself, and
    /// the usual escaping would turn quotes into literal bytes.
    pub verbatim: bool,
}

impl CommandLine {
    pub fn new(program: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
            verbatim: false,
        }
    }

    /// The same command started by `launcher`, whose own arguments come first.
    pub fn launched_by(self, launcher: impl Into<String>, mut args: Vec<String>) -> Self {
        args.push(self.program);
        args.extend(self.args);
        Self {
            program: launcher.into(),
            args,
            verbatim: self.verbatim,
        }
    }

    /// The process to spawn, without a console window on Windows.
    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        #[cfg(windows)]
        {
            command.creation_flags(HIDDEN_WINDOW);
            if self.verbatim {
                for argument in &self.args {
                    command.raw_arg(argument);
                }
                return command;
            }
        }
        command.args(&self.args);
        command
    }

    /// `command` for a process that leads its own session, which makes its tree `isolated`.
    pub fn session_command(&self) -> Command {
        #[allow(unused_mut, reason = "Windows has no sessions of this kind")]
        let mut command = self.command();
        #[cfg(unix)]
        // SAFETY: between fork and exec only the system call `setsid` runs.
        unsafe {
            command.pre_exec(|| Ok(rustix::process::setsid().map(|_| ())?));
        }
        command
    }
}
