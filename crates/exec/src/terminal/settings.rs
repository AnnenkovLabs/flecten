//! Terminal settings with every default filled in.

use std::time::Duration;

use fl_base::{Error, Result};
use fl_config::{
    HarnessConfig, default_terminal_env_allowlist, default_terminal_shell,
    full_terminal_env_allowlist,
};
use fl_ports::{TerminalLimits, TerminalPorts, TerminalSettings};

use super::host::outside_environment;

/// The settings of a session without a configuration.
pub fn default_terminal_settings() -> TerminalSettings {
    TerminalSettings {
        shell: default_terminal_shell(cfg!(windows)).to_owned(),
        env_allowlist: default_terminal_env_allowlist(cfg!(windows)),
        scrollback: 1000,
        command_timeout: Duration::from_secs(120),
        session_timeout: None,
        job_wait: Duration::from_secs(30),
        job_timeout: None,
        ansi: true,
        notifications: true,
        default_persistent: false,
        max_log_bytes: 1024 * 1024,
        limits: TerminalLimits {
            max_processes: 512,
            max_memory_bytes: 4 * 1024 * 1024 * 1024,
            ports: Some(TerminalPorts {
                min: 1024,
                max: u16::MAX,
            }),
        },
    }
}

/// The settings a configuration asks for. Without the sandbox a command gets the whole
/// environment, unless the configuration names the variables.
pub fn terminal_settings(config: &HarnessConfig) -> Result<TerminalSettings> {
    let terminal = &config.terminal;
    let defaults = default_terminal_settings();
    let shell = terminal.shell.clone().unwrap_or(defaults.shell);
    if shell.trim().is_empty() {
        return Err(Error::invalid("shell must not be empty"));
    }
    let env_allowlist = match &terminal.env_allowlist {
        Some(names) => names
            .iter()
            .filter(|name| !name.is_empty())
            .cloned()
            .collect(),
        None if config.sandbox.enabled => defaults.env_allowlist,
        None => {
            let names: Vec<String> = outside_environment().into_keys().collect();
            full_terminal_env_allowlist(cfg!(windows), &names)
        }
    };
    let ports = match terminal.ports {
        None => defaults.limits.ports,
        Some(None) => None,
        Some(Some(range)) => Some(TerminalPorts {
            min: u16::try_from(range.min).map_err(|_| port_error())?,
            max: u16::try_from(range.max).map_err(|_| port_error())?,
        }),
    };
    Ok(TerminalSettings {
        shell,
        env_allowlist,
        scrollback: u32::try_from(terminal.scrollback).unwrap_or(u32::MAX),
        command_timeout: Duration::from_millis(terminal.command_timeout_ms),
        session_timeout: None,
        job_wait: Duration::from_millis(terminal.job_wait_ms),
        job_timeout: terminal.job_timeout_ms.map(Duration::from_millis),
        ansi: terminal.ansi,
        notifications: terminal.notify_on_exit,
        default_persistent: defaults.default_persistent,
        max_log_bytes: defaults.max_log_bytes,
        limits: TerminalLimits {
            max_processes: u32::try_from(terminal.max_processes).unwrap_or(u32::MAX),
            max_memory_bytes: terminal.max_memory_mb.saturating_mul(1024 * 1024),
            ports,
        },
    })
}

fn port_error() -> Error {
    Error::invalid("limits.ports must stay within 1..65535")
}

#[cfg(test)]
mod tests {
    use super::*;
    use fl_config::PortRange;

    #[test]
    fn an_empty_configuration_gives_the_defaults() {
        let mut config = HarnessConfig::default();
        config.sandbox.enabled = true;
        assert_eq!(
            terminal_settings(&config).unwrap(),
            default_terminal_settings()
        );
    }

    #[test]
    fn reads_every_setting() {
        let mut config = HarnessConfig::default();
        config.sandbox.enabled = false;
        let names = terminal_settings(&config).unwrap().env_allowlist;
        assert!(names.contains(&"CARGO_HOME".to_owned()));
        assert!(names.contains(&"CARGO_PKG_NAME".to_owned()));

        config.terminal.env_allowlist = Some(vec!["A".to_owned(), String::new()]);
        config.terminal.ports = Some(None);
        config.terminal.job_timeout_ms = Some(5000);
        config.terminal.max_memory_mb = 2;
        let settings = terminal_settings(&config).unwrap();
        assert_eq!(settings.env_allowlist, ["A"]);
        assert_eq!(settings.limits.ports, None);
        assert_eq!(settings.limits.max_memory_bytes, 2 * 1024 * 1024);
        assert_eq!(settings.job_timeout, Some(Duration::from_secs(5)));

        config.terminal.ports = Some(Some(PortRange {
            min: 1,
            max: 70_000,
        }));
        assert!(terminal_settings(&config).is_err());
        config.terminal.ports = None;
        config.terminal.shell = Some(" ".to_owned());
        let error = terminal_settings(&config).unwrap_err();
        assert_eq!(error.message, "shell must not be empty");
    }
}
