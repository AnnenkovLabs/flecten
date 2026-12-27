//! The paths and hosts the tools of a session may use.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::paths::{canonical_path, resolve, resolve_from};
use fl_base::{BoxFuture, task};
use fl_ports::{
    DEFAULT_PROTECTED_READ_PREFIXES, DEFAULT_PROTECTED_WRITE_PREFIXES, MemoryAccess,
    SandboxDecision, SandboxPolicy, browser_folder, expand_home, is_env_file,
};

use crate::shell::{parse_shell, program_name, programs, shell_paths};

const NETWORK_COMMANDS: [&str; 11] = [
    "curl", "ftp", "nc", "ncat", "netcat", "ping", "scp", "sftp", "ssh", "telnet", "wget",
];
const PRIVILEGED_COMMANDS: [&str; 3] = ["doas", "su", "sudo"];

/// What a `WorkspacePolicy` is made from.
#[derive(Debug, Clone, Default)]
pub struct WorkspacePolicyOptions {
    pub workspace_root: PathBuf,
    /// Folders outside the workspace that are open.
    pub external_paths: Vec<PathBuf>,
    pub allow_network: bool,
    /// Refused besides the protected files every project has; `~` is the home folder.
    pub read_deny_prefixes: Vec<String>,
    pub write_deny_prefixes: Vec<String>,
    /// Names of host variables a command gets.
    pub env_allowlist: Vec<String>,
}

/// Keeps the tools of a session inside its workspace and away from protected files.
#[derive(Clone)]
pub struct WorkspacePolicy {
    options: Arc<WorkspacePolicyOptions>,
    /// Where the links of the workspace led when the policy was made, so that nobody can swap it
    /// for another folder later. Nothing is open without it.
    root: Option<PathBuf>,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Read,
    Write,
}

/// A path with its links followed.
struct Real {
    path: PathBuf,
    is_link: bool,
}

impl WorkspacePolicy {
    pub fn new(options: WorkspacePolicyOptions) -> Self {
        let mut external_paths: Vec<PathBuf> = Vec::new();
        for path in &options.external_paths {
            // A folder that cannot be resolved stays closed.
            if let Some(path) = canonical_path(path)
                .ok()
                .filter(|path| !external_paths.contains(path))
            {
                external_paths.push(path);
            }
        }
        let workspace_root = resolve(&options.workspace_root);
        let root = canonical_path(&workspace_root).ok();
        let options = WorkspacePolicyOptions {
            workspace_root,
            external_paths,
            ..options
        };
        Self {
            options: Arc::new(options),
            root,
        }
    }

    fn check(
        &self,
        path: PathBuf,
        mode: Mode,
        prefixes: Vec<String>,
    ) -> BoxFuture<'static, SandboxDecision> {
        let policy = self.clone();
        let label = mode.label();
        let work = move || Ok(policy.decide(&path.to_string_lossy(), mode, &prefixes));
        let work = task::blocking("sandbox check", Box::new(work));
        Box::pin(async move {
            work.await
                .unwrap_or_else(|error| deny(format!("{label} could not be verified: {error}.")))
        })
    }

    fn decide(&self, path: &str, mode: Mode, prefixes: &[String]) -> SandboxDecision {
        let label = mode.label();
        let root = &self.options.workspace_root;
        if path.trim().is_empty() {
            return deny(format!("{label}: path is empty."));
        }
        if path.contains('\0') {
            return deny(format!("{label}: path contains a null byte."));
        }
        let lexical = resolve_from(root, &expand_home(path));
        let Some(real) = follow(&lexical) else {
            return deny(format!(
                "{label} \"{path}\" could not be verified: could not resolve symlink."
            ));
        };
        let shown = shown(&real.path);
        let is_env = |path: &Path| {
            let name = path.file_name().map(|name| name.to_string_lossy());
            name.is_some_and(|name| is_env_file(&name))
        };
        // A folder of this name is a Python environment.
        if (is_env(&lexical) || is_env(&real.path)) && !real.path.is_dir() {
            return deny(format!(
                "{label} \"{shown}\" denied: protected path \".env\"."
            ));
        }
        if let Some(prefix) = prefixes
            .iter()
            .find(|prefix| self.protects(prefix, mode, &lexical, &real.path))
        {
            return deny(format!(
                "{label} \"{shown}\" denied: protected path \"{prefix}\"."
            ));
        }
        if !self.is_open(&real.path) {
            return deny(if real.is_link {
                format!("{label} \"{shown}\" denied: symlink resolves outside the workspace.")
            } else {
                format!(
                    "{label} \"{shown}\" denied: path is outside the workspace (\"{}\").",
                    root.display()
                )
            });
        }
        allow(format!(
            "{label} \"{shown}\" allowed: path is inside the workspace."
        ))
    }

    /// Whether a protected path covers one, by its name or by where the links of either lead.
    fn protects(&self, prefix: &str, mode: Mode, lexical: &Path, real: &Path) -> bool {
        let defaults: &[&str] = match mode {
            Mode::Read => &DEFAULT_PROTECTED_READ_PREFIXES,
            Mode::Write => &DEFAULT_PROTECTED_WRITE_PREFIXES,
        };
        // The files every project has are protected in the open outside folders too.
        let is_everywhere = defaults.contains(&prefix) && !prefix.starts_with('~');
        let others = self.options.external_paths.iter().filter(|_| is_everywhere);
        std::iter::once(&self.options.workspace_root)
            .chain(others)
            .any(|root| {
                let full = resolve_from(root, &expand_home(prefix));
                contains(&full, lexical)
                    || contains(&full, real)
                    || follow(&full).is_some_and(|target| contains(&target.path, real))
            })
    }

    fn is_open(&self, path: &Path) -> bool {
        self.root
            .iter()
            .chain(&self.options.external_paths)
            .any(|root| contains(root, path))
    }
}

impl SandboxPolicy for WorkspacePolicy {
    fn workspace_root(&self) -> &Path {
        &self.options.workspace_root
    }

    fn allow_network(&self) -> bool {
        self.options.allow_network
    }

    fn env_allowlist(&self) -> &[String] {
        &self.options.env_allowlist
    }

    fn external_paths(&self) -> &[PathBuf] {
        &self.options.external_paths
    }

    fn with_external_paths(&self, paths: &[PathBuf]) -> Arc<dyn SandboxPolicy> {
        let options = WorkspacePolicyOptions::clone(&self.options);
        Arc::new(Self::new(WorkspacePolicyOptions {
            external_paths: paths.to_vec(),
            ..options
        }))
    }

    fn check_read<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, SandboxDecision> {
        let prefixes = with_defaults(
            &DEFAULT_PROTECTED_READ_PREFIXES,
            &self.options.read_deny_prefixes,
        );
        self.check(path.to_owned(), Mode::Read, prefixes)
    }

    fn check_write<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, SandboxDecision> {
        let prefixes = with_defaults(
            &DEFAULT_PROTECTED_WRITE_PREFIXES,
            &self.options.write_deny_prefixes,
        );
        self.check(path.to_owned(), Mode::Write, prefixes)
    }

    fn check_memory(&self, access: MemoryAccess) -> BoxFuture<'_, SandboxDecision> {
        let path = self
            .options
            .workspace_root
            .join(".flecten")
            .join("memory.json");
        let (mode, own) = match access {
            MemoryAccess::Read => (Mode::Read, &self.options.read_deny_prefixes),
            MemoryAccess::Write => (Mode::Write, &self.options.write_deny_prefixes),
        };
        self.check(
            path,
            mode,
            with_defaults(&DEFAULT_PROTECTED_READ_PREFIXES, own),
        )
    }

    /// shortcut: only what a command names is checked here; what its processes do is left to the
    /// sandbox of the system.
    fn check_shell(&self, command: &str, cwd: Option<&Path>) -> SandboxDecision {
        if command.trim().is_empty() {
            return deny("Shell: empty command.".into());
        }
        for command in parse_shell(command).commands {
            for argv in programs(&command.argv) {
                let name = argv
                    .first()
                    .map(|word| program_name(&word.value))
                    .unwrap_or_default();
                if PRIVILEGED_COMMANDS.contains(&name.as_str()) {
                    return deny(format!(
                        "Shell: \"{name}\" requires privileges unavailable in the sandbox."
                    ));
                }
                if !self.options.allow_network && NETWORK_COMMANDS.contains(&name.as_str()) {
                    return deny(format!(
                        "Shell: \"{name}\" uses the network; network access is disabled."
                    ));
                }
            }
        }
        for path in shell_paths(command, cwd.unwrap_or(&self.options.workspace_root)) {
            if !self.is_open(&path) {
                let path = path.display();
                return deny(format!(
                    "Shell: path \"{path}\" is outside allowed workspace roots."
                ));
            }
        }
        allow("Shell: command satisfies sandbox policy.".into())
    }

    fn check_network(&self, host: &str) -> SandboxDecision {
        if host.trim().is_empty() {
            return deny("Network: host is empty.".into());
        }
        if !self.options.allow_network {
            return deny("Network: network access is disabled by sandbox policy.".into());
        }
        allow(format!("Network access allowed for \"{host}\"."))
    }
}

impl Mode {
    fn label(self) -> &'static str {
        match self {
            Self::Read => "Read",
            Self::Write => "Write",
        }
    }
}

fn with_defaults(defaults: &[&str], own: &[String]) -> Vec<String> {
    let browser = browser_folder().to_string_lossy().into_owned();
    let defaults = defaults.iter().map(|prefix| (*prefix).to_owned());
    defaults
        .chain([browser])
        .chain(own.iter().cloned())
        .collect()
}

/// The real path of what exists with the missing rest after it. Nothing for a link that leads
/// nowhere, because the file it would create could be anywhere.
fn follow(path: &Path) -> Option<Real> {
    let mut existing = path;
    let mut missing = Vec::new();
    loop {
        if let Ok(found) = fs::symlink_metadata(existing) {
            let mut path = fl_base::paths::canonical_existing_path(existing).ok()?;
            path.extend(missing.iter().rev());
            return Some(Real {
                path,
                is_link: found.is_symlink(),
            });
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name);
                existing = parent;
            }
            _ => {
                return Some(Real {
                    path: path.to_owned(),
                    is_link: false,
                });
            }
        }
    }
}

/// The volumes of macOS and Windows ignore case by default, so another spelling is the same file.
fn contains(root: &Path, path: &Path) -> bool {
    if cfg!(any(windows, target_os = "macos")) {
        let fold = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
        return fold(path).starts_with(fold(root));
    }
    path.starts_with(root)
}

/// Paths of Windows are named with forward slashes and in lowercase, as the rules spell them.
fn shown(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.replace('\\', "/").to_lowercase()
    } else {
        text.into_owned()
    }
}

fn allow(reason: String) -> SandboxDecision {
    SandboxDecision {
        allowed: true,
        reason,
    }
}

fn deny(reason: String) -> SandboxDecision {
    SandboxDecision {
        allowed: false,
        reason,
    }
}
