//! What a session may touch: paths and hosts by policy, processes by the sandbox of the system.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fl_base::BoxFuture;
use fl_base::paths::{home_dir, resolve, resolve_from};

/// Protected in every folder that is open for writing: what steers git, the agent and its rules.
pub const DEFAULT_PROTECTED_WRITE_PREFIXES: [&str; 18] = [
    ".git",
    ".agents",
    ".codex",
    ".mcp.json",
    ".flecten",
    ".liquid",
    ".flecten-migration",
    "flecten.config.json",
    "liquid.config.json",
    "AGENTS.md",
    "secrets.json",
    ".env",
    ".env.local",
    ".env.development",
    ".env.production",
    ".env.test",
    "~/.ssh",
    "~/.aws",
];

/// Files with secrets, which nobody reads either.
pub const DEFAULT_PROTECTED_READ_PREFIXES: [&str; 12] = [
    ".flecten-migration",
    ".flecten/secrets.json",
    ".liquid/secrets.json",
    "secrets.json",
    ".env",
    ".env.local",
    ".env.development",
    ".env.production",
    ".env.test",
    "~/.ssh",
    "~/.aws",
    "~/.flecten/browser",
];

/// Endings of environment files that hold an example and no secret.
const ENV_EXAMPLES: [&str; 6] = [
    "example", "sample", "template", "dist", "defaults", "schema",
];

/// Whether a file of this name holds the environment of a program, in any folder: `.env` and
/// `.env.staging`, but not `.env.example`.
pub fn is_env_file(name: &str) -> bool {
    let name = name.to_lowercase();
    name == ".env"
        || name.strip_prefix(".env.").is_some_and(|rest| {
            !rest
                .rsplit('.')
                .next()
                .is_some_and(|end| ENV_EXAMPLES.contains(&end))
        })
}

/// Where the agent browser keeps its vault, cookies and history: the profile, the folder of a named
/// settings file, or `~/.flecten`. They belong to the person, so never to a project, and no tool
/// may touch them.
pub fn browser_folder() -> PathBuf {
    browser_folder_from(&|name| fl_base::env::text(name))
}

fn browser_folder_from(read: &dyn Fn(&str) -> Option<String>) -> PathBuf {
    let named = |name| fl_base::env::product_from(name, read).map(PathBuf::from);
    let beside = |config: PathBuf| config.parent().map(Path::to_owned);
    let base = named("PROFILE").or_else(|| named("CONFIG").and_then(beside));
    let base = base.unwrap_or_else(|| home_dir().join(".flecten"));
    resolve(&base).join("browser")
}

/// `path` with the home folder in place of a leading `~`.
pub fn expand_home(path: &str) -> PathBuf {
    if path == "~" {
        return home_dir();
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return home_dir().join(rest);
    }
    match path.strip_prefix("~\\") {
        Some(rest) => rest
            .split('\\')
            .fold(home_dir(), |dir, part| dir.join(part)),
        None => PathBuf::from(path),
    }
}

/// The absolute path of a rule: `~` is the home folder and the rest is relative to `cwd`. On
/// Windows in lowercase and with forward slashes, so that spellings compare equal.
pub fn permission_path(path: &str, cwd: &Path) -> PathBuf {
    let absolute = resolve_from(cwd, &expand_home(path));
    if cfg!(windows) {
        let text = absolute.to_string_lossy();
        return PathBuf::from(text.replace('\\', "/").to_lowercase());
    }
    absolute
}

/// The longest a new sandbox of a chat can take: 3 min of checkout, 30 min of setup and a minute to
/// spare. Every hop that waits for one adds a minute to the hop inside it, so the inner side answers
/// first.
pub const SANDBOX_WAIT: Duration = Duration::from_secs(34 * 60);

/// Whether the policy allows something and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxDecision {
    pub allowed: bool,
    pub reason: String,
}

/// How the memory file is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryAccess {
    Read,
    Write,
}

/// The paths and hosts a session may use.
pub trait SandboxPolicy: Send + Sync {
    fn workspace_root(&self) -> &Path;

    fn allow_network(&self) -> bool;

    /// Names of host variables a command gets.
    fn env_allowlist(&self) -> &[String];

    /// Folders outside the workspace that are open.
    fn external_paths(&self) -> &[PathBuf];

    /// The same policy with these outside folders open.
    fn with_external_paths(&self, paths: &[PathBuf]) -> Arc<dyn SandboxPolicy>;

    /// Follows links before it decides.
    fn check_read<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, SandboxDecision>;

    /// Follows links before it decides.
    fn check_write<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, SandboxDecision>;

    /// Whether the memory tool may use its own file, which file tools may not write.
    fn check_memory(&self, access: MemoryAccess) -> BoxFuture<'_, SandboxDecision>;

    /// Checks the programs and paths a command names; `cwd` is the workspace when absent.
    fn check_shell(&self, command: &str, cwd: Option<&Path>) -> SandboxDecision;

    fn check_network(&self, host: &str) -> SandboxDecision;
}

/// How processes are confined by the system.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OsSandbox {
    /// False runs the process without confinement.
    pub enabled: bool,
    pub allow_network: bool,
    pub workspace_root: PathBuf,
    /// Names of host variables that pass.
    pub env_allowlist: Vec<String>,
    pub writable_paths: Vec<PathBuf>,
    pub read_only_paths: Vec<PathBuf>,
    pub read_denied_paths: Vec<PathBuf>,
    /// Places with credentials or with control over the computer. A command sees one only when the
    /// person opened it: then it, or a folder in it, is among `writable_paths`.
    pub closed_paths: Vec<PathBuf>,
    /// Folder the process sees as its temporary one.
    pub temporary_directory: Option<PathBuf>,
    /// Hides the home folder except for the read-only paths; only the workspace is writable.
    pub isolated: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_files_are_known_by_name() {
        for name in [
            ".env",
            ".ENV",
            ".env.staging",
            ".env.local",
            ".env.production.local",
        ] {
            assert!(is_env_file(name), "{name}");
        }
        for name in [
            ".env.example",
            ".env.local.sample",
            ".envrc",
            "env",
            "a.env",
        ] {
            assert!(!is_env_file(name), "{name}");
        }
    }

    #[test]
    fn the_browser_folder_follows_the_profile_or_the_named_settings() {
        let of = |values: &[(&str, &str)]| {
            let read = |name: &str| {
                values
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| value.to_string())
            };
            browser_folder_from(&read)
        };
        let (profile, config) = (
            ("FLECTEN_PROFILE", "/srv/me"),
            ("FLECTEN_CONFIG", "/etc/fl/a.json"),
        );
        assert_eq!(
            of(&[profile, config]),
            resolve(Path::new("/srv/me/browser"))
        );
        assert_eq!(of(&[config]), resolve(Path::new("/etc/fl/browser")));
        assert_eq!(of(&[]), home_dir().join(".flecten/browser"));
    }
}
