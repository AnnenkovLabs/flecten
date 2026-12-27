//! Shells: where they are and how they are given a command.

use super::host::{Host, windows_path, with_host};
use crate::process::CommandLine;

/// Shells whose arguments differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShellKind {
    Cmd,
    PowerShell,
    Bash,
    Zsh,
    Fish,
    Nu,
    Other,
}

impl ShellKind {
    pub fn of(shell: &str) -> Self {
        match shell_name(shell).to_lowercase().as_str() {
            "cmd" => Self::Cmd,
            "powershell" | "pwsh" => Self::PowerShell,
            "bash" => Self::Bash,
            "zsh" => Self::Zsh,
            "fish" => Self::Fish,
            "nu" => Self::Nu,
            _ => Self::Other,
        }
    }
}

/// The program name of a shell without its folder and `.exe`.
pub fn shell_name(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    match name
        .len()
        .checked_sub(4)
        .and_then(|at| name.split_at_checked(at))
    {
        Some((stem, extension)) if extension.eq_ignore_ascii_case(".exe") => stem,
        _ => name,
    }
}

/// Arguments of the shell in a terminal of the agent.
pub(crate) fn shell_args(shell: &str) -> Vec<String> {
    strings(match ShellKind::of(shell) {
        ShellKind::Cmd => &["/d", "/q", "/k"],
        ShellKind::PowerShell => &["-NoLogo", "-NoProfile", "-NoExit"],
        ShellKind::Bash => &["-i", "+m"],
        // Nobody answers its questions to the terminal, and fish waits ten seconds for that.
        ShellKind::Fish => &["--features=no-query-term", "-i"],
        _ => &["-i"],
    })
}

/// Arguments of the shell in a terminal of the user, with job control.
pub(crate) fn interactive_shell_args(shell: &str, macos: bool) -> Vec<String> {
    strings(match ShellKind::of(shell) {
        ShellKind::Cmd => &["/k"],
        ShellKind::PowerShell => &["-NoLogo"],
        ShellKind::Bash | ShellKind::Zsh | ShellKind::Fish if macos => &["-l", "-i"],
        ShellKind::Nu if macos => &["-l"],
        ShellKind::Nu => &[],
        _ => &["-i"],
    })
}

/// Starts the login shell with its output thrown away: what a profile prints is no output of the
/// command. The real streams wait as 3 and 4.
const LOGIN: &str = r#"exec 3>&1 4>&2 >/dev/null 2>&1; exec "$0" -lc "$1""#;
/// Takes the streams back once the profile has run, and runs the command. Its children do not get
/// the variable.
const RUN: &str = r#"exec >&3 2>&4 3>&- 4>&-; typeset +x FLECTEN_COMMAND; eval "$FLECTEN_COMMAND""#;

/// One command run by `shell`.
pub fn shell_command(shell: &str, command: &str) -> CommandLine {
    let kind = ShellKind::of(shell);
    if cfg!(unix) && matches!(kind, ShellKind::Bash | ShellKind::Zsh) {
        return CommandLine {
            script: Some(command.to_owned()),
            ..CommandLine::new(shell, strings(&["-c", LOGIN, shell, RUN]))
        };
    }
    let (flags, command, verbatim): (&[&str], _, _) = match kind {
        ShellKind::Cmd => (&["/d", "/s", "/c"], format!("\"{command}\""), true),
        ShellKind::PowerShell => (
            &["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"],
            command.to_owned(),
            false,
        ),
        _ => (&["-lc"], command.to_owned(), false),
    };
    let mut args = strings(flags);
    args.push(command);
    CommandLine {
        program: shell.to_owned(),
        args,
        verbatim,
        script: None,
    }
}

/// The path of a shell given by name or path, or nothing when it is not installed.
pub fn resolve_shell(shell: &str) -> Option<String> {
    with_host(|host| resolve(shell, host))
}

pub(crate) fn resolve(shell: &str, host: &Host<'_>) -> Option<String> {
    let existing = |path: String| (host.is_file)(&path).then_some(path);
    if shell.contains(['/', '\\']) {
        return existing(shell.to_owned());
    }
    if let Some(found) = (host.which)(shell) {
        return Some(found);
    }
    if !host.windows() {
        return None;
    }
    let root = host.system_root();
    match shell_name(shell).to_lowercase().as_str() {
        "cmd" => host
            .text("ComSpec")
            .and_then(existing)
            .or_else(|| existing(windows_path(&root?, &["System32", "cmd.exe"]))),
        "powershell" => existing(windows_path(
            &root?,
            &["System32", "WindowsPowerShell", "v1.0", "powershell.exe"],
        )),
        _ => None,
    }
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|&value| value.to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::host::System;

    #[test]
    fn each_shell_gets_a_command_in_its_own_way() {
        let line = r#"echo "a b" & dir"#;
        let quoted = format!("\"{line}\"");
        let powershell = ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", line];
        let cases: [(&str, &[&str], bool); 4] = [
            ("C:\\Windows\\cmd.EXE", &["/d", "/s", "/c", &quoted], true),
            ("pwsh.exe", &powershell, false),
            ("powershell", &powershell, false),
            ("/bin/sh", &["-lc", line], false),
        ];
        for (shell, args, verbatim) in cases {
            let command = shell_command(shell, line);
            assert_eq!(
                (command.program.as_str(), command.verbatim),
                (shell, verbatim)
            );
            assert_eq!(command.args, args);
        }
        assert_eq!(shell_args("cmd.exe"), ["/d", "/q", "/k"]);
        assert_eq!(
            shell_args("powershell.exe"),
            ["-NoLogo", "-NoProfile", "-NoExit"]
        );
    }

    #[test]
    fn the_shells_of_windows_are_found_without_a_search_path() {
        let cmd = "D:\\Shells\\cmd.exe";
        let powershell = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe";
        let env = [("COMSPEC", cmd), ("systemroot", "C:\\Windows")]
            .map(|(name, value)| (name.to_owned(), value.into()))
            .into();
        let host = Host {
            system: System::Windows,
            env: &env,
            is_file: &|path| [cmd, powershell].contains(&path),
            which: &|_| None,
        };
        assert_eq!(resolve("cmd.exe", &host).as_deref(), Some(cmd));
        assert_eq!(resolve("powershell", &host).as_deref(), Some(powershell));
        assert_eq!(resolve("pwsh", &host), None);
    }
}
