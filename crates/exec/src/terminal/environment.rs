//! What a command and a shell of the user find in their environment.

use std::collections::BTreeMap;
use std::ffi::OsString;

use fl_config::default_terminal_env_allowlist;

use super::host::{Environment, Host, System, windows_path, with_host};

/// The environment of a command: the allowed variables of this process, then `explicit` over them,
/// and settings that keep programs from paging or asking for a password. `allowed` is the default
/// list when absent.
pub fn build_environment(
    cwd: &str,
    shell: &str,
    explicit: &BTreeMap<String, String>,
    allowed: Option<&[String]>,
) -> Environment {
    with_host(|host| build(cwd, shell, explicit, allowed, host))
}

fn build(
    cwd: &str,
    shell: &str,
    explicit: &BTreeMap<String, String>,
    allowed: Option<&[String]>,
    host: &Host<'_>,
) -> Environment {
    let defaults = default_terminal_env_allowlist(host.windows());
    let allowed = allowed.unwrap_or(&defaults);
    // Windows ignores the case of names, so each variable gets the one spelling of the lists.
    let spelled = |name: &str| {
        defaults
            .iter()
            .chain(allowed.iter().rev())
            .find(|known| host.windows() && known.eq_ignore_ascii_case(name))
            .map_or(name, String::as_str)
            .to_owned()
    };
    let mut env = Environment::new();
    for name in allowed {
        let name = spelled(name);
        let value = if host.windows() {
            host.env
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(&name))
                .map(|(_, value)| value)
        } else {
            host.env.get(&name)
        };
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            env.insert(name, value.clone());
        }
    }
    for (name, value) in explicit {
        env.insert(spelled(name), value.into());
    }
    env.insert("SHELL".to_owned(), shell.into());
    env.insert("PWD".to_owned(), cwd.into());
    if !env.contains_key("PATH") {
        env.insert("PATH".to_owned(), default_path(&env, host).into());
    }
    if !env.contains_key("HOME") {
        let profile = env.get("USERPROFILE").cloned();
        let profile = profile
            .or_else(|| Some(host.text("USERPROFILE")?.into()))
            .filter(|_| host.windows());
        env.insert("HOME".to_owned(), profile.unwrap_or_else(|| cwd.into()));
    }
    for (name, value) in [
        ("TERM", "xterm-256color"),
        ("PAGER", "cat"),
        ("GIT_PAGER", "cat"),
        ("GIT_TERMINAL_PROMPT", "0"),
    ] {
        env.entry(name.to_owned()).or_insert_with(|| value.into());
    }
    env
}

fn default_path(env: &Environment, host: &Host<'_>) -> String {
    if !host.windows() {
        return "/usr/local/bin:/usr/bin:/bin".to_owned();
    }
    let given = |name: &str| Some(env.get(name)?.to_string_lossy().into_owned());
    let root = given("SystemRoot")
        .or_else(|| given("WINDIR"))
        .or_else(|| host.system_root())
        .unwrap_or_else(|| "C:\\Windows".to_owned());
    [
        windows_path(&root, &["System32"]),
        root.clone(),
        windows_path(&root, &["System32", "WindowsPowerShell", "v1.0"]),
    ]
    .join(";")
}

/// The environment of a shell of the user: everything this process has except what belongs to the
/// app itself.
pub fn build_interactive_environment(
    cwd: &str,
    shell: &str,
    explicit: &BTreeMap<String, String>,
) -> Environment {
    with_host(|host| build_interactive(cwd, shell, explicit, host))
}

fn build_interactive(
    cwd: &str,
    shell: &str,
    explicit: &BTreeMap<String, String>,
    host: &Host<'_>,
) -> Environment {
    const APP_PREFIXES: [&str; 4] = ["FLECTEN_", "LIQUID_", "ELECTRON_", "NODE_CHANNEL_"];
    const APP_NAMES: [&str; 4] = [
        "CHROME_DESKTOP",
        "GDK_BACKEND",
        "ORIGINAL_XDG_CURRENT_DESKTOP",
        "NO_COLOR",
    ];
    let mut env = host.env.clone();
    env.retain(|name, _| {
        !APP_NAMES.contains(&name.as_str())
            && !APP_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
    });
    env.extend(
        explicit
            .iter()
            .map(|(name, value)| (name.clone(), OsString::from(value))),
    );
    for (name, value) in [
        ("TERM", "xterm-256color"),
        ("COLORTERM", "truecolor"),
        ("TERM_PROGRAM", "Flecten"),
        ("SHELL", shell),
        ("PWD", cwd),
    ] {
        env.insert(name.to_owned(), value.into());
    }
    let set = |name: &str| env.get(name).is_some_and(|value| !value.is_empty());
    if host.system != System::Windows && !set("LANG") && !set("LC_ALL") {
        env.insert("LANG".to_owned(), "en_US.UTF-8".into());
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map<V: for<'a> From<&'a str>>(pairs: &[(&str, &str)]) -> BTreeMap<String, V> {
        pairs
            .iter()
            .map(|&(name, value)| (name.to_owned(), V::from(value)))
            .collect()
    }

    fn host(system: System, env: &Environment) -> Host<'_> {
        Host {
            system,
            env,
            is_file: &|_| false,
            which: &|_| None,
        }
    }

    fn text(env: &Environment, name: &str) -> Option<String> {
        Some(env.get(name)?.to_str().unwrap().to_owned())
    }

    #[test]
    fn a_command_gets_only_allowed_variables() {
        let own = map(&[
            ("PATH", "/bin"),
            ("HOME", "/home/me"),
            ("SECRET_KEY", "s"),
            ("LANG", ""),
        ]);
        let explicit = map(&[("EXTRA", "1"), ("PWD", "/other"), ("SHELL", "/x")]);
        let host = host(System::Linux, &own);
        let env = build("/work", "/bin/bash", &explicit, None, &host);
        let expected: Environment = map(&[
            ("EXTRA", "1"),
            ("GIT_PAGER", "cat"),
            ("GIT_TERMINAL_PROMPT", "0"),
            ("HOME", "/home/me"),
            ("PAGER", "cat"),
            ("PATH", "/bin"),
            ("PWD", "/work"),
            ("SHELL", "/bin/bash"),
            ("TERM", "xterm-256color"),
        ]);
        assert_eq!(env, expected);

        let allowed = ["SECRET_KEY".to_owned()];
        let env = build("/work", "/bin/bash", &map(&[]), Some(&allowed), &host);
        assert_eq!(text(&env, "SECRET_KEY").as_deref(), Some("s"));
        assert_eq!(
            text(&env, "PATH").as_deref(),
            Some("/usr/local/bin:/usr/bin:/bin")
        );
        assert_eq!(text(&env, "HOME").as_deref(), Some("/work"));
    }

    #[test]
    fn windows_ignores_the_case_of_names() {
        let own = map(&[
            ("Path", "C:\\bin"),
            ("SYSTEMROOT", "C:\\Windows"),
            ("UserProfile", "C:\\Users\\me"),
        ]);
        let explicit = map(&[("path", "D:\\bin")]);
        let env = build(
            "C:\\w",
            "cmd.exe",
            &explicit,
            None,
            &host(System::Windows, &own),
        );
        assert_eq!(text(&env, "PATH").as_deref(), Some("D:\\bin"));
        assert_eq!(text(&env, "SystemRoot").as_deref(), Some("C:\\Windows"));
        assert_eq!(text(&env, "HOME").as_deref(), Some("C:\\Users\\me"));
        assert!(!env.contains_key("Path") && !env.contains_key("path"));

        let bare = map(&[("windir", "D:\\Win\\")]);
        let env = build(
            "C:\\w",
            "cmd.exe",
            &map(&[]),
            None,
            &host(System::Windows, &bare),
        );
        assert_eq!(
            text(&env, "PATH").as_deref(),
            Some("D:\\Win\\System32;D:\\Win\\;D:\\Win\\System32\\WindowsPowerShell\\v1.0")
        );
    }

    #[test]
    fn a_shell_of_the_user_gets_everything_but_the_app() {
        let own = map(&[
            ("AWS_PROFILE", "dev"),
            ("FLECTEN_TOKEN", "x"),
            ("LIQUID_HOME", "x"),
            ("ELECTRON_RUN_AS_NODE", "1"),
            ("NODE_CHANNEL_FD", "3"),
            ("NO_COLOR", "1"),
            ("CHROME_DESKTOP", "x"),
            ("TERM", "dumb"),
        ]);
        let explicit = map(&[("FLECTEN_TAB", "7")]);
        let env = build_interactive("/w", "/bin/zsh", &explicit, &host(System::Linux, &own));
        let expected: Environment = map(&[
            ("AWS_PROFILE", "dev"),
            ("COLORTERM", "truecolor"),
            ("FLECTEN_TAB", "7"),
            ("LANG", "en_US.UTF-8"),
            ("PWD", "/w"),
            ("SHELL", "/bin/zsh"),
            ("TERM", "xterm-256color"),
            ("TERM_PROGRAM", "Flecten"),
        ]);
        assert_eq!(env, expected);

        let own = map(&[("LC_ALL", "C")]);
        let env = build_interactive("/w", "/bin/zsh", &map(&[]), &host(System::Linux, &own));
        assert!(!env.contains_key("LANG"));
        let env = build_interactive("/w", "cmd", &map(&[]), &host(System::Windows, &map(&[])));
        assert!(!env.contains_key("LANG"));
    }
}
