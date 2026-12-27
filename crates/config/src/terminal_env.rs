//! Which environment variables reach commands, and the shell that runs them.

const ENV: [&str; 9] = [
    "PATH", "HOME", "USER", "SHELL", "TERM", "LANG", "LC_ALL", "TMPDIR", "PWD",
];

const WINDOWS_ENV: [&str; 20] = [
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
    "ProgramW6432",
    "SystemDrive",
    "USERNAME",
    "PROCESSOR_ARCHITECTURE",
    "NUMBER_OF_PROCESSORS",
    "OS",
];

/// Toolchain variables a container passes on.
pub const CONTAINER_TOOLCHAIN_ENV: [&str; 14] = [
    "VIRTUAL_ENV",
    "CONDA_PREFIX",
    "PYTHONPATH",
    "GOPATH",
    "CARGO_HOME",
    "RUSTUP_HOME",
    "JAVA_HOME",
    "NODE_PATH",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "CC",
    "CXX",
    "PKG_CONFIG_PATH",
];

/// The allowlist when the settings name none.
pub fn default_terminal_env_allowlist(windows: bool) -> Vec<String> {
    let extra: &[&str] = if windows { &WINDOWS_ENV } else { &[] };
    ENV.iter()
        .chain(extra)
        .map(|&name| name.to_owned())
        .collect()
}

/// The default allowlist, the toolchain variables and every name in `environment`.
pub fn full_terminal_env_allowlist(windows: bool, environment: &[String]) -> Vec<String> {
    let mut names = default_terminal_env_allowlist(windows);
    let toolchain = CONTAINER_TOOLCHAIN_ENV.iter().map(|&n| n.to_owned());
    for name in toolchain.chain(environment.iter().cloned()) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The shell of a terminal when the settings name none.
pub fn default_terminal_shell(windows: bool) -> &'static str {
    if windows {
        "cmd.exe"
    } else if std::path::Path::new("/bin/bash").exists() {
        "/bin/bash"
    } else {
        // NixOS and the like keep it elsewhere: the one on PATH.
        "bash"
    }
}
