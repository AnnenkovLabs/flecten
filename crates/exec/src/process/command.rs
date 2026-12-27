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
    /// The text that the shell runs, for a shell that takes it from `SCRIPT_VARIABLE`.
    pub script: Option<String>,
}

/// Holds the text of a command. Among the arguments every `pkill -f` would find it, and with it
/// the shell that runs the `pkill`.
pub(crate) const SCRIPT_VARIABLE: &str = "FLECTEN_COMMAND";

impl CommandLine {
    pub fn new(program: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
            verbatim: false,
            script: None,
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
            script: self.script,
        }
    }

    /// Goes into the environment of the process, after everything that clears or fills it.
    pub fn script_variable(&self) -> Option<(&'static str, &str)> {
        Some((SCRIPT_VARIABLE, self.script.as_deref()?))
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
