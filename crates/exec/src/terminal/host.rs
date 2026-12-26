use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;

/// Variables a process starts with.
pub type Environment = BTreeMap<String, OsString>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum System {
    Linux,
    MacOs,
    Windows,
}

/// What the choice of shells and environments asks the system, so that tests can check the rules
/// of every system on any of them.
#[derive(Clone, Copy)]
pub(crate) struct Host<'a> {
    pub system: System,
    pub env: &'a Environment,
    pub is_file: &'a dyn Fn(&str) -> bool,
    pub which: &'a dyn Fn(&str) -> Option<String>,
}

impl Host<'_> {
    pub fn windows(&self) -> bool {
        self.system == System::Windows
    }

    /// A variable without white space around it; nothing when it is blank. Windows ignores the
    /// case of names.
    pub fn text(&self, name: &str) -> Option<String> {
        let value = if self.windows() {
            let (_, value) = self
                .env
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))?;
            value
        } else {
            self.env.get(name)?
        };
        let value = value.to_string_lossy().trim().to_owned();
        (!value.is_empty()).then_some(value)
    }

    /// The folder of Windows itself.
    pub fn system_root(&self) -> Option<String> {
        self.text("SystemRoot").or_else(|| self.text("WINDIR"))
    }
}

/// Asks this system.
pub(crate) fn with_host<T>(ask: impl FnOnce(&Host<'_>) -> T) -> T {
    let system = if cfg!(windows) {
        System::Windows
    } else if cfg!(target_os = "macos") {
        System::MacOs
    } else {
        System::Linux
    };
    ask(&Host {
        system,
        env: &host_environment(),
        is_file: &|path| Path::new(path).is_file(),
        which: &|name| {
            let found = fl_base::env::which(name)?;
            Some(found.to_string_lossy().into_owned())
        },
    })
}

/// The environment of this process.
pub(crate) fn host_environment() -> Environment {
    std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value)))
        .collect()
}

/// The environment of this process without the variables of the app itself. A command that got
/// `FLECTEN_PROFILE` would read and write the settings of the person instead of its own.
pub fn outside_environment() -> Environment {
    let mut environment = host_environment();
    environment.retain(|name, _| !belongs_to_app(name));
    environment
}

/// Whether `name` steers this process and means nothing to the programs it starts.
pub(super) fn belongs_to_app(name: &str) -> bool {
    ["FLECTEN_", "LIQUID_", "ELECTRON_", "NODE_CHANNEL_"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// `parts` below a Windows folder.
pub(crate) fn windows_path(root: &str, parts: &[&str]) -> String {
    let mut path = root.trim_end_matches(['\\', '/']).to_owned();
    for part in parts {
        path.push('\\');
        path.push_str(part);
    }
    path
}

#[cfg(test)]
mod tests {
    use super::belongs_to_app;

    #[test]
    fn the_variables_of_the_app_stay_with_the_app() {
        assert!(belongs_to_app("FLECTEN_PROFILE") && belongs_to_app("LIQUID_CONFIG"));
        assert!(belongs_to_app("ELECTRON_RUN_AS_NODE") && !belongs_to_app("PATH"));
    }
}
