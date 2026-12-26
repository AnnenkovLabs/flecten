//! The shells the user can open a terminal with.

use std::collections::HashSet;
use std::fs;

use fl_proto::terminal::TerminalProfile;

use super::host::{Host, windows_path, with_host};
use super::shell::{resolve, shell_name};

/// Shells of `/etc/shells` that are not for working in.
const EXCLUDED: [&str; 11] = [
    "false",
    "true",
    "nologin",
    "git-shell",
    "scponly",
    "sftp-server",
    "rbash",
    "rksh",
    "rzsh",
    "rsh",
    "systemd-home-fallback-shell",
];

/// The shell of the user: `configured` when it exists, then the one of the account.
pub fn detect_default_user_shell(configured: Option<&str>) -> String {
    with_host(|host| default_shell(configured, host))
}

fn default_shell(configured: Option<&str>, host: &Host<'_>) -> String {
    let configured = configured.map(|shell| shell.trim().to_owned());
    let (account, known, last): (_, &[&str], _) = if host.windows() {
        (None, &["pwsh", "powershell", "cmd.exe"], "cmd.exe")
    } else {
        let known = &["zsh", "bash", "/bin/bash", "/bin/sh"];
        (host.text("SHELL"), known, "/bin/sh")
    };
    configured
        .into_iter()
        .chain(account)
        .filter(|shell| !shell.is_empty())
        .chain(known.iter().map(|&shell| shell.to_owned()))
        .find_map(|shell| resolve(&shell, host))
        .unwrap_or_else(|| last.to_owned())
}

/// The installed shells, the default one first.
pub fn list_shell_profiles(configured: Option<&str>) -> Vec<TerminalProfile> {
    let listed = if cfg!(windows) {
        String::new()
    } else {
        fs::read_to_string("/etc/shells").unwrap_or_default()
    };
    with_host(|host| profiles(configured, &listed, host))
}

fn profiles(configured: Option<&str>, listed: &str, host: &Host<'_>) -> Vec<TerminalProfile> {
    let default = default_shell(configured, host);
    let default_key = key(&default, host);
    let candidates = if host.windows() {
        windows_candidates(host)
    } else {
        unix_candidates(listed, host)
    };
    let mut seen = HashSet::new();
    let mut profiles: Vec<TerminalProfile> = Vec::new();
    for candidate in [default].into_iter().chain(candidates) {
        let Some(shell) = resolve(&candidate, host) else {
            continue;
        };
        let key = key(&shell, host);
        if !seen.insert(key.clone()) {
            continue;
        }
        let name = shell_name(&shell).to_lowercase();
        let id = if profiles.iter().any(|profile| profile.id == name) {
            format!("{name}-{}", profiles.len())
        } else {
            name
        };
        profiles.push(TerminalProfile {
            id,
            label: label(&shell),
            is_default: key == default_key,
            shell,
        });
    }
    profiles
}

/// Two paths of one shell have the same key.
fn key(shell: &str, host: &Host<'_>) -> String {
    if host.windows() {
        return shell.to_lowercase();
    }
    fl_base::paths::real_path(std::path::Path::new(shell)).map_or_else(
        |_| shell.to_owned(),
        |path| path.to_string_lossy().into_owned(),
    )
}

fn unix_candidates(listed: &str, host: &Host<'_>) -> Vec<String> {
    let known = [
        "zsh", "bash", "fish", "nu", "pwsh", "elvish", "xonsh", "dash", "ksh", "tcsh", "sh",
    ];
    let listed = listed
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with('/'))
        .filter(|line| !EXCLUDED.contains(&shell_name(line).to_lowercase().as_str()));
    host.text("SHELL")
        .into_iter()
        .chain(known.map(str::to_owned))
        .chain(listed.map(str::to_owned))
        .collect()
}

fn windows_candidates(host: &Host<'_>) -> Vec<String> {
    const GIT_BASH: [&str; 3] = ["Git", "bin", "bash.exe"];
    let programs = host
        .text("ProgramFiles")
        .unwrap_or_else(|| "C:\\Program Files".to_owned());
    let mut shells = vec!["pwsh".to_owned(), "powershell".to_owned()];
    shells.extend(host.text("ComSpec"));
    shells.push("cmd.exe".to_owned());
    shells.push(windows_path(&programs, &GIT_BASH));
    shells.extend(
        host.text("ProgramFiles(x86)")
            .map(|programs| windows_path(&programs, &GIT_BASH)),
    );
    shells.extend(
        host.text("LOCALAPPDATA")
            .map(|data| windows_path(&data, &["Programs", "Git", "bin", "bash.exe"])),
    );
    shells.extend(
        [
            "C:\\msys64\\usr\\bin\\bash.exe",
            "C:\\msys64\\usr\\bin\\zsh.exe",
            "nu",
            "wsl.exe",
        ]
        .map(str::to_owned),
    );
    shells
}

fn label(shell: &str) -> String {
    let name = shell_name(shell);
    match name.to_lowercase().as_str() {
        "bash" if shell.to_lowercase().contains("\\git\\") => "Git Bash",
        "zsh" => "zsh",
        "bash" => "bash",
        "fish" => "fish",
        "nu" => "nushell",
        "sh" => "sh",
        "pwsh" => "PowerShell",
        "powershell" => "Windows PowerShell",
        "cmd" => "Command Prompt",
        "wsl" => "WSL",
        "" => shell,
        _ => name,
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::host::{Environment, System};

    fn environment(pairs: &[(&str, &str)]) -> Environment {
        pairs
            .iter()
            .map(|&(name, value)| (name.to_owned(), value.into()))
            .collect()
    }

    #[test]
    fn the_shell_of_the_account_comes_first() {
        let env = environment(&[("SHELL", " /opt/fish ")]);
        let host = Host {
            system: System::Linux,
            env: &env,
            is_file: &|path| {
                ["/opt/fish", "/opt/rbash", "/opt/dash", "/opt/git-shell"].contains(&path)
            },
            which: &|name| {
                ["zsh", "sh"]
                    .contains(&name)
                    .then(|| format!("/opt/{name}"))
            },
        };
        assert_eq!(default_shell(None, &host), "/opt/fish");
        assert_eq!(default_shell(Some("zsh"), &host), "/opt/zsh");
        assert_eq!(default_shell(Some("/gone"), &host), "/opt/fish");

        let listed = "# shells\n/opt/rbash\n/opt/git-shell\n /opt/dash\n/opt/gone\n";
        let found = profiles(None, listed, &host);
        let view: Vec<_> = found
            .iter()
            .map(|profile| {
                (
                    profile.id.as_str(),
                    profile.shell.as_str(),
                    profile.is_default,
                )
            })
            .collect();
        assert_eq!(
            view,
            [
                ("fish", "/opt/fish", true),
                ("zsh", "/opt/zsh", false),
                ("sh", "/opt/sh", false),
                ("dash", "/opt/dash", false),
            ]
        );
    }

    #[test]
    fn windows_shells_have_readable_names() {
        let env = environment(&[("ComSpec", "C:\\Windows\\system32\\cmd.exe")]);
        let files = [
            "C:\\Windows\\system32\\cmd.exe",
            "C:\\Program Files\\Git\\bin\\bash.exe",
            "C:\\msys64\\usr\\bin\\bash.exe",
        ];
        let host = Host {
            system: System::Windows,
            env: &env,
            is_file: &|path| files.contains(&path),
            which: &|name| (name == "cmd.exe").then(|| "c:\\windows\\System32\\CMD.EXE".to_owned()),
        };
        let found = profiles(None, "", &host);
        let view: Vec<_> = found
            .iter()
            .map(|profile| {
                (
                    profile.id.as_str(),
                    profile.label.as_str(),
                    profile.is_default,
                )
            })
            .collect();
        assert_eq!(
            view,
            [
                ("cmd", "Command Prompt", true),
                ("bash", "Git Bash", false),
                ("bash-2", "bash", false),
            ]
        );
    }

    #[test]
    fn powershell_is_the_first_choice_of_windows() {
        let env = environment(&[("ProgramFiles", "D:\\Programs")]);
        let host = Host {
            system: System::Windows,
            env: &env,
            is_file: &|path| path == "D:\\Programs\\Git\\bin\\bash.exe",
            which: &|name| {
                ["pwsh", "cmd.exe"]
                    .contains(&name)
                    .then(|| format!("C:\\{name}"))
            },
        };
        let found = profiles(None, "", &host);
        let view: Vec<_> = found
            .iter()
            .map(|profile| (profile.label.as_str(), profile.is_default))
            .collect();
        assert_eq!(
            view,
            [
                ("PowerShell", true),
                ("Command Prompt", false),
                ("Git Bash", false)
            ]
        );
    }
}
