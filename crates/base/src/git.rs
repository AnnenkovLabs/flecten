use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::sync::LazyLock;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};
use tokio::time::{Instant, sleep_until};

use crate::foreign_git::{check_git_trust, untrusted_git_variables};
use crate::{Abort, BoxFuture, Error, KeyedSerializer, Result, Turn, process, strings};

/// The variables of a git process. It gets nothing else.
pub type GitEnvironment = BTreeMap<String, OsString>;

static REPOSITORIES: LazyLock<KeyedSerializer> = LazyLock::new(KeyedSerializer::new);

/// One writer per repository, so that branch and worktree changes never race. `common` is the
/// common git folder; a turn must not ask for another turn of the same repository.
pub fn repository_turn(common: &Path, abort: &Abort) -> BoxFuture<'static, Result<Turn>> {
    REPOSITORIES.turn(&common.to_string_lossy(), abort)
}

/// How long output may still arrive after git itself has ended.
const DRAIN: Duration = Duration::from_secs(1);
const CHUNK: usize = 16 * 1024;

const WINDOWS_KEYS: [&str; 15] = [
    "SystemRoot",
    "WINDIR",
    "ComSpec",
    "PATHEXT",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "HOMEDRIVE",
    "HOMEPATH",
    "ProgramData",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "SystemDrive",
];

/// The least that git needs: where programs and the home folder are, and English messages. No
/// credentials and no `GIT_*` variables of the person get through.
pub fn git_base_environment() -> GitEnvironment {
    base_environment(cfg!(windows), &|name| std::env::var_os(name))
}

fn base_environment(windows: bool, read: &dyn Fn(&str) -> Option<OsString>) -> GitEnvironment {
    let read = |name: &str| read(name).filter(|value| !value.is_empty());
    let mut environment = GitEnvironment::new();
    if windows {
        let known = WINDOWS_KEYS
            .iter()
            .filter_map(|key| Some((key.to_string(), read(key)?)));
        environment.extend(known);
    }
    let path = if windows {
        r"C:\Windows\System32"
    } else {
        "/usr/bin:/bin"
    };
    let root = if windows { r"C:\" } else { "/" };
    let home = read("HOME").or_else(|| read("USERPROFILE").filter(|_| windows));
    environment.insert(
        "PATH".to_owned(),
        read("PATH").unwrap_or_else(|| path.into()),
    );
    environment.insert("HOME".to_owned(), home.unwrap_or_else(|| root.into()));
    environment.insert("LC_ALL".to_owned(), "C".into());
    environment
}

#[derive(Clone, Debug, Default)]
pub struct GitCall {
    pub input: Option<Vec<u8>>,
    /// When the process is killed and the call reports `timed_out`.
    pub deadline: Option<Instant>,
    /// Ends the process once stdout would exceed this many bytes; the call reports `truncated`.
    pub max_output: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitOutput {
    /// The exit code; 128 and the signal number for a killed process.
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub timed_out: bool,
    pub truncated: bool,
}

impl GitOutput {
    /// Stdout as text.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
}

/// Runs git and collects its output. Fails only when the process cannot start or the project is not
/// trusted enough; any exit code is a result. Dropping the future kills the process.
pub fn run_git<'a>(
    binary: &'a OsStr,
    args: &'a [&'a str],
    cwd: &'a Path,
    environment: &'a GitEnvironment,
    call: GitCall,
) -> BoxFuture<'a, Result<GitOutput>> {
    // A git folder that the caller names is one of ours, with settings of ours.
    if environment.contains_key("GIT_DIR") {
        return start_git(binary, args, cwd, environment, call);
    }
    Box::pin(async move {
        check_git_trust()?;
        let mut environment = environment.clone();
        environment.extend(untrusted_git_variables(&|name| {
            environment.get(name).cloned()
        }));
        start_git(binary, args, cwd, &environment, call).await
    })
}

pub(crate) fn start_git<'a>(
    binary: &'a OsStr,
    args: &'a [&'a str],
    cwd: &'a Path,
    environment: &'a GitEnvironment,
    call: GitCall,
) -> BoxFuture<'a, Result<GitOutput>> {
    Box::pin(async move {
        if call
            .deadline
            .is_some_and(|deadline| deadline <= Instant::now())
        {
            return Ok(GitOutput {
                code: 124,
                timed_out: true,
                ..GitOutput::default()
            });
        }
        let mut command = Command::new(binary);
        command
            .args(args)
            .current_dir(cwd)
            .env_clear()
            .envs(environment)
            .kill_on_drop(true);
        command.stdin(if call.input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let child = command
            .spawn()
            .map_err(|error| Error::file("run", Path::new(binary), error))?;
        collect(child, call).await
    })
}

async fn collect(mut child: Child, call: GitCall) -> Result<GitOutput> {
    let (Some(mut stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(Error::internal("the pipes of a new process are missing"));
    };
    let mut output = GitOutput::default();
    let mut messages = Vec::new();
    let mut has_input = call.input.is_some();
    let input = child.stdin.take().zip(call.input);
    let feed = async move {
        if let Some((pipe, data)) = input {
            process::feed(pipe, data).await;
        }
    };
    tokio::pin!(feed);
    let mut status: Option<ExitStatus> = None;
    let mut until = call.deadline;
    let (mut reads_output, mut reads_messages) = (true, true);
    while status.is_none() || reads_output || reads_messages {
        output.stdout.reserve(CHUNK);
        messages.reserve(CHUNK);
        tokio::select! {
            read = stdout.read_buf(&mut output.stdout), if reads_output => {
                reads_output = read.is_ok_and(|bytes| bytes > 0);
                if call.max_output.is_some_and(|max| output.stdout.len() > max) {
                    output.stdout.truncate(call.max_output.unwrap_or_default());
                    output.truncated = true;
                    reads_output = false;
                    let _ = child.start_kill();
                }
            }
            read = stderr.read_buf(&mut messages), if reads_messages => {
                reads_messages = read.is_ok_and(|bytes| bytes > 0);
            }
            () = &mut feed, if has_input => has_input = false,
            exit = child.wait(), if status.is_none() => {
                status = Some(exit?);
                until = Some(Instant::now() + DRAIN);
            }
            () = sleep_until(until.unwrap_or_else(Instant::now)), if until.is_some() => {
                if status.is_some() {
                    // A hook left a process behind that keeps the pipes open for as long as it runs.
                    break;
                }
                output.timed_out = true;
                until = None;
                let _ = child.start_kill();
            }
        }
    }
    output.code = status.map_or(-1, exit_code);
    output.stderr = strings::lossy(messages);
    Ok(output)
}

fn exit_code(status: ExitStatus) -> i32 {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return 128 + signal;
    }
    status.code().unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::base_environment;
    use std::ffi::OsString;

    fn read(name: &str) -> Option<OsString> {
        match name {
            "PATH" => Some("".into()),
            "USERPROFILE" => Some(r"C:\Users\me".into()),
            "SystemRoot" => Some(r"C:\Windows".into()),
            "GIT_DIR" | "GITHUB_TOKEN" => Some("no".into()),
            _ => None,
        }
    }

    #[test]
    fn the_environment_has_only_what_git_needs() {
        let unix = base_environment(false, &read);
        let expected = [("HOME", "/"), ("LC_ALL", "C"), ("PATH", "/usr/bin:/bin")];
        assert_eq!(
            unix,
            expected
                .map(|(key, value)| (key.to_owned(), value.into()))
                .into()
        );

        let windows = base_environment(true, &read);
        assert_eq!(windows["HOME"], r"C:\Users\me");
        assert_eq!(windows["PATH"], r"C:\Windows\System32");
        assert_eq!(windows.len(), 5);
    }
}
