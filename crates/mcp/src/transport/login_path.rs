//! The `PATH` of the login shell. An app started from the Dock or as a service gets a short one,
//! without the folders of Homebrew or nvm, so `npx` and `uvx` are not found.

use std::ffi::OsStr;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;
use tokio::sync::OnceCell;

const TIME_LIMIT: Duration = Duration::from_secs(10);

/// Read once. Nothing when the process has a terminal, whose shell has given it that `PATH`
/// already, or when the shell does not answer.
pub(crate) async fn login_path() -> Option<&'static str> {
    static PATH: OnceCell<Option<String>> = OnceCell::const_new();
    PATH.get_or_init(read).await.as_deref()
}

async fn read() -> Option<String> {
    // An interactive shell would also take the terminal over.
    if cfg!(windows) || std::fs::File::open("/dev/tty").is_ok() {
        return None;
    }
    path_of(&std::env::var_os("SHELL")?).await
}

async fn path_of(shell: &OsStr) -> Option<String> {
    let mut command = Command::new(shell);
    // Interactive too: nvm and others are set up in the file of interactive shells.
    command
        .args(["-ilc", "printf '\\0'; /usr/bin/env -0"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(TIME_LIMIT, command.output()).await;
    path_in(&output.ok()?.ok()?.stdout)
}

/// The `PATH` record of `env -0`. What the start files print stays in a record before it.
fn path_in(output: &[u8]) -> Option<String> {
    let mut records = output.split(|byte| *byte == 0);
    let path = records.find_map(|record| record.strip_prefix(b"PATH="))?;
    let path = String::from_utf8(path.to_vec()).ok()?;
    (!path.is_empty()).then_some(path)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_shell_is_asked_for_its_path() {
        let path = path_of(OsStr::new("/bin/sh")).await.unwrap();
        assert!(path.contains("/bin"), "{path}");
        assert_eq!(
            path_in(b"welcome\n\0A=1\0PATH=/a:/b\0"),
            Some("/a:/b".to_owned())
        );
        assert_eq!(path_in(b"nothing"), None);
    }
}
