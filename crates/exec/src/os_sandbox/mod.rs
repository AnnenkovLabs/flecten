//! Confines commands with the means of the system: bubblewrap on Linux, `sandbox-exec` on macOS.

mod bubblewrap;
mod isolated;
mod made;
mod protection;
mod run;
mod seatbelt;
mod toolchains;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use fl_base::{Error, Result};
use fl_ports::OsSandbox;
use fl_ports::codes::SANDBOX_UNSUPPORTED;

pub use fl_ports::{
    DEFAULT_PROTECTED_READ_PREFIXES, DEFAULT_PROTECTED_WRITE_PREFIXES, permission_path,
};
pub use made::Unmade;
pub use run::{SandboxOutputSink, SandboxedOutput, SandboxedRun, run_sandboxed};
pub(crate) use seatbelt::git_folders;

use crate::process::CommandLine;
#[cfg(target_os = "linux")]
use crate::process::tool_output;

const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// The means that confines a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxKind {
    Bubblewrap,
    Seatbelt,
    None,
}

impl SandboxKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bubblewrap => "bubblewrap",
            Self::Seatbelt => "seatbelt",
            Self::None => "none",
        }
    }
}

/// What this system offers, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxDetection {
    pub kind: SandboxKind,
    /// The program that confines; empty for `None`.
    pub program: String,
    pub reason: String,
}

/// Looks for the program that confines commands here.
pub fn detect_sandbox() -> SandboxDetection {
    if cfg!(target_os = "linux") {
        let found = fl_base::env::which("bwrap");
        let program = found.map(|path| path.to_string_lossy().into_owned());
        if let Some(program) = program.as_deref().filter(|program| !starts(program)) {
            return unavailable(format!(
                "{program} is installed but cannot start a sandbox here: user namespaces may be restricted."
            ));
        }
        return bubblewrap_at(program);
    }
    if cfg!(target_os = "macos") {
        return seatbelt_when(Path::new(SANDBOX_EXEC).exists());
    }
    let system = if cfg!(windows) {
        "win32"
    } else {
        std::env::consts::OS
    };
    unavailable(format!("OS sandbox is not supported on {system}."))
}

/// Whether `bwrap` can make its namespaces here. Once it could, it is not asked again.
#[cfg(target_os = "linux")]
fn starts(program: &str) -> bool {
    static STARTED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    if STARTED.get().is_some() {
        return true;
    }
    let args = [
        "--ro-bind",
        "/",
        "/",
        "--unshare-pid",
        "--proc",
        "/proc",
        "--dev",
        "/dev",
        "--",
        "true",
    ];
    let started = tool_output(program, &args, std::time::Duration::from_secs(5)).is_some();
    if started {
        let _ = STARTED.set(());
    }
    started
}

#[cfg(not(target_os = "linux"))]
fn starts(_program: &str) -> bool {
    true
}

fn bubblewrap_at(program: Option<String>) -> SandboxDetection {
    match program {
        Some(program) => SandboxDetection {
            kind: SandboxKind::Bubblewrap,
            reason: format!("bwrap found: {program}."),
            program,
        },
        None => unavailable("bwrap not found; OS sandbox unavailable.".to_owned()),
    }
}

fn seatbelt_when(installed: bool) -> SandboxDetection {
    if !installed {
        return unavailable(format!("{SANDBOX_EXEC} not found; OS sandbox unavailable."));
    }
    SandboxDetection {
        kind: SandboxKind::Seatbelt,
        program: SANDBOX_EXEC.to_owned(),
        reason: format!("sandbox-exec found: {SANDBOX_EXEC}."),
    }
}

fn unavailable(reason: String) -> SandboxDetection {
    SandboxDetection {
        kind: SandboxKind::None,
        program: String::new(),
        reason,
    }
}

/// The command confined by `policy`. `Err` has the code `SANDBOX_UNSUPPORTED` when this system
/// cannot do it. The environment is not part of it: a value would show in the list of processes.
pub fn sandbox_command(
    command: CommandLine,
    policy: &OsSandbox,
    cwd: &Path,
    detection: &SandboxDetection,
) -> Result<CommandLine> {
    let args = match detection.kind {
        SandboxKind::Bubblewrap => bubblewrap::arguments(policy, cwd),
        SandboxKind::Seatbelt => vec!["-p".to_owned(), seatbelt::profile(policy)],
        SandboxKind::None => {
            return Err(Error::new(
                SANDBOX_UNSUPPORTED,
                format!("OS sandbox unavailable: {}", detection.reason),
            ));
        }
    };
    Ok(command.launched_by(&detection.program, args))
}

/// The temporary folder by the name it has inside the sandbox, for `TMPDIR`.
pub fn sandbox_temporary_directory<'a>(
    policy: &'a OsSandbox,
    detection: &SandboxDetection,
) -> Option<&'a Path> {
    let folder = policy.temporary_directory.as_deref()?;
    let mounted =
        detection.kind == SandboxKind::Bubblewrap && !opens(&policy.writable_paths, "/tmp");
    Some(if mounted { Path::new("/tmp") } else { folder })
}

fn opens(paths: &[PathBuf], path: &str) -> bool {
    paths.iter().any(|open| open == Path::new(path))
}

/// Whether `path` is below `root`.
fn is_inside(path: &Path, root: &Path) -> bool {
    path != root && path.starts_with(root)
}

/// The paths without empty ones and repeats, in their order.
fn unique(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    paths
        .into_iter()
        .filter(|path| !path.as_os_str().is_empty() && seen.insert(path.clone()))
        .collect()
}

/// Arguments of a launcher that name paths.
#[derive(Default)]
struct Arguments(Vec<String>);

impl Arguments {
    fn flags(&mut self, flags: &[&str]) {
        self.0.extend(flags.iter().map(|&flag| flag.to_owned()));
    }

    /// A flag and the paths it takes.
    fn paths(&mut self, flag: &str, paths: &[&Path]) {
        self.0.push(flag.to_owned());
        self.0
            .extend(paths.iter().map(|path| path.to_string_lossy().into_owned()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_what_was_found_and_what_is_missing() {
        let found = bubblewrap_at(Some("/usr/bin/bwrap".to_owned()));
        assert_eq!(found.kind, SandboxKind::Bubblewrap);
        assert_eq!(found.reason, "bwrap found: /usr/bin/bwrap.");
        let missing = bubblewrap_at(None);
        assert_eq!(missing.kind, SandboxKind::None);
        assert_eq!(missing.reason, "bwrap not found; OS sandbox unavailable.");
        assert_eq!(seatbelt_when(true).kind, SandboxKind::Seatbelt);
        assert_eq!(
            seatbelt_when(false).reason,
            "/usr/bin/sandbox-exec not found; OS sandbox unavailable."
        );
        let error = sandbox_command(
            CommandLine::new("ls", Vec::new()),
            &OsSandbox::default(),
            Path::new("/"),
            &missing,
        )
        .unwrap_err();
        assert_eq!(error.code, SANDBOX_UNSUPPORTED);
        assert_eq!(
            error.message,
            "OS sandbox unavailable: bwrap not found; OS sandbox unavailable."
        );
    }

    #[test]
    fn the_temporary_folder_has_its_name_inside() {
        let mut policy = OsSandbox {
            temporary_directory: Some("/scratch".into()),
            ..OsSandbox::default()
        };
        let bubblewrap = bubblewrap_at(Some("bwrap".to_owned()));
        let seen = |policy: &OsSandbox, detection: &SandboxDetection| {
            sandbox_temporary_directory(policy, detection).map(Path::to_owned)
        };
        assert_eq!(seen(&policy, &bubblewrap), Some("/tmp".into()));
        assert_eq!(seen(&policy, &seatbelt_when(true)), Some("/scratch".into()));
        policy.writable_paths = vec!["/tmp".into()];
        assert_eq!(seen(&policy, &bubblewrap), Some("/scratch".into()));
    }
}
