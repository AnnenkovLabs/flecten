//! Servers that run as a child process.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use fl_base::strings::Utf8Decoder;
use fl_base::{Result, env, paths, task, utf16};
use fl_config::McpStdioServerConfig;
use indexmap::IndexMap;
use rmcp::transport::TokioChildProcess;
use tokio::io::AsyncReadExt;
use tokio::process::{ChildStderr, Command};

use crate::problem::Failure;

const MAX_STDERR: usize = 8000;
const MAX_MESSAGE: usize = 10 * 1024 * 1024;

/// Gets the end of what the process has written to its error output so far.
pub(crate) type OnStderr = Box<dyn FnMut(String) + Send>;

/// The variables a server gets without asking. The rest can hold secrets of the person.
#[cfg(not(windows))]
const INHERITED: &[&str] = &["HOME", "LOGNAME", "PATH", "SHELL", "TERM", "USER"];
#[cfg(windows)]
const INHERITED: &[&str] = &[
    "APPDATA",
    "COMSPEC",
    "HOMEDRIVE",
    "HOMEPATH",
    "LOCALAPPDATA",
    "PATH",
    "PATHEXT",
    "PROCESSOR_ARCHITECTURE",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "PROGRAMW6432",
    "SYSTEMDRIVE",
    "SYSTEMROOT",
    "TEMP",
    "USERNAME",
    "USERPROFILE",
    "WINDIR",
];

fn same_name(left: &str, right: &str) -> bool {
    if cfg!(windows) {
        left.eq_ignore_ascii_case(right)
    } else {
        left == right
    }
}

/// The folders of the login shell, then those that only this process has.
fn joined(own: String, login: &str) -> String {
    let mut folders: Vec<PathBuf> = std::env::split_paths(login).collect();
    for folder in std::env::split_paths(&own) {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    let joined = std::env::join_paths(folders).ok();
    joined
        .and_then(|path| path.into_string().ok())
        .unwrap_or(own)
}

/// `login` is the `PATH` of the login shell, when this process does not have it.
fn environment(own: &IndexMap<String, String>, login: Option<&str>) -> Vec<(String, String)> {
    let inherited = INHERITED.iter().filter_map(|name| {
        let mut value = std::env::var(name).ok()?;
        if let Some(login) = login.filter(|_| *name == "PATH") {
            value = joined(value, login);
        }
        // A function that a shell exported.
        let is_function = value.starts_with("()");
        let replaced = own.keys().any(|key| same_name(key, name));
        (!is_function && !replaced).then(|| ((*name).to_owned(), value))
    });
    inherited
        .chain(
            own.iter()
                .map(|(name, value)| (name.clone(), value.clone())),
        )
        .collect()
}

fn program(command: &str, variables: &[(String, String)]) -> Result<PathBuf> {
    if Path::new(command).components().count() != 1 || command.contains(std::path::is_separator) {
        return Ok(command.into());
    }
    let path = variables.iter().find(|(name, _)| same_name(name, "PATH"));
    let path = path.map_or("", |(_, value)| value.as_str());
    env::which_in(command, path.as_ref())
        .ok_or_else(|| Failure::RuntimeMissing.error(format!("{command} is not installed")))
}

/// Starts the process of a server in its folder, relative to `cwd`.
pub(crate) fn start(
    config: &McpStdioServerConfig,
    cwd: &Path,
    login: Option<&str>,
    on_stderr: OnStderr,
) -> Result<TokioChildProcess> {
    let variables = environment(&config.env, login);
    let mut command = Command::new(program(&config.command, &variables)?);
    command
        .args(&config.args)
        .env_clear()
        .envs(variables)
        .current_dir(paths::resolve_from(
            cwd,
            Path::new(config.cwd.as_deref().unwrap_or(".")),
        ));
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let (process, stderr) = TokioChildProcess::builder(command)
        .stderr(Stdio::piped())
        .max_line_length(MAX_MESSAGE)
        .spawn()
        .map_err(|error| {
            let missing = error.kind() == std::io::ErrorKind::NotFound;
            let failure = if missing {
                Failure::RuntimeMissing
            } else {
                Failure::Closed
            };
            failure.error(format!("Cannot start {}: {error}", config.command))
        })?;
    if let Some(stderr) = stderr {
        task::spawn("mcp-stderr", Box::pin(read_stderr(stderr, on_stderr)));
    }
    Ok(process)
}

async fn read_stderr(mut stderr: ChildStderr, mut on_stderr: OnStderr) {
    let mut decoder = Utf8Decoder::new();
    let mut text = String::new();
    let mut chunk = [0; 8192];
    while let Ok(size @ 1..) = stderr.read(&mut chunk).await {
        text.push_str(&decoder.push(&chunk[..size]));
        text = utf16::tail(&text, MAX_STDERR).to_owned();
        on_stderr(text.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::problem::Failure;

    #[test]
    fn a_server_gets_few_variables_and_its_own_win() {
        let own = IndexMap::from([
            ("HOME".to_owned(), "/own".to_owned()),
            ("KEY".to_owned(), "1".to_owned()),
        ]);
        let variables = environment(&own, None);
        let value = |name: &str| {
            let found: Vec<_> = variables.iter().filter(|(key, _)| key == name).collect();
            (found.len() == 1).then(|| found[0].1.as_str())
        };
        assert_eq!((value("HOME"), value("KEY")), (Some("/own"), Some("1")));
        assert!(value("PATH").is_some());
        assert_eq!(value("CARGO_MANIFEST_DIR"), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_folders_of_the_login_shell_are_searched_too() {
        let path = joined("/usr/bin:/bin".to_owned(), "/opt/brew/bin:/usr/bin");
        assert_eq!(path, "/opt/brew/bin:/usr/bin:/bin");
    }

    #[test]
    fn a_program_that_is_not_installed_is_named() {
        let error = program(
            "flecten-no-such-program",
            &environment(&IndexMap::new(), None),
        )
        .unwrap_err();
        assert_eq!(error.message, "flecten-no-such-program is not installed");
        assert_eq!(Failure::of(&error), Some(&Failure::RuntimeMissing));
        assert_eq!(program("./server", &[]).unwrap(), PathBuf::from("./server"));
    }
}
