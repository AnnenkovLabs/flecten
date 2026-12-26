//! The variables and the confinement of the commands that a session runs.

use std::collections::BTreeMap;
use std::ffi::OsString;

use fl_exec::Environment;
use fl_ports::{OsSandbox, SandboxPolicy, ToolContext};
use fl_tool_util::scratch_environment;

/// Keeps programs from paging, asking and drawing.
pub(crate) const NON_INTERACTIVE: [(&str, &str); 9] = [
    ("GIT_PAGER", "cat"),
    ("PAGER", "cat"),
    ("GIT_TERMINAL_PROMPT", "0"),
    ("NO_COLOR", "1"),
    ("FORCE_COLOR", "0"),
    ("TERM", "dumb"),
    ("DEBIAN_FRONTEND", "noninteractive"),
    ("NPM_CONFIG_UPDATE_NOTIFIER", "false"),
    ("PIP_DISABLE_PIP_VERSION_CHECK", "1"),
];

/// The variables of this process that are named in `names`.
pub(crate) fn picked(names: &[String]) -> BTreeMap<String, String> {
    let value = |name: &String| Some((name.clone(), std::env::var(name).ok()?));
    names.iter().filter_map(value).collect()
}

/// Every variable of this process. The search path has one spelling, or that of the session would
/// not replace it.
pub(crate) fn inherited() -> Environment {
    std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value)))
        .map(|(name, value)| {
            let is_path = cfg!(windows) && name.eq_ignore_ascii_case("PATH");
            (if is_path { "PATH".to_owned() } else { name }, value)
        })
        .collect()
}

/// What `policy` lets through of this process, then `defaults`, then the variables of the session.
pub(crate) fn session_variables(
    context: &ToolContext,
    policy: Option<&dyn SandboxPolicy>,
    defaults: &[(&str, &str)],
) -> BTreeMap<String, String> {
    let mut variables = policy.map_or_else(BTreeMap::new, |policy| picked(policy.env_allowlist()));
    let defaults = defaults.iter();
    variables.extend(defaults.map(|&(name, value)| (name.to_owned(), value.to_owned())));
    variables.extend(
        context
            .env
            .iter()
            .map(|(name, value)| (name.clone(), value.clone())),
    );
    variables
}

/// The variables that point at the scratch folder of the session.
pub(crate) fn scratch_variables(context: &ToolContext) -> BTreeMap<String, String> {
    scratch_environment(context.scratch_dir.as_deref(), cfg!(windows))
}

/// `variables` as a process takes them.
pub(crate) fn owned(
    variables: BTreeMap<String, String>,
) -> impl Iterator<Item = (String, OsString)> {
    variables
        .into_iter()
        .map(|(name, value)| (name, value.into()))
}

/// The confinement with the scratch folder of the session as its temporary folder.
pub(crate) fn with_scratch(policy: &OsSandbox, context: &ToolContext) -> OsSandbox {
    let scratch = context.scratch_dir.as_deref().map(Into::into);
    OsSandbox {
        temporary_directory: scratch.or_else(|| policy.temporary_directory.clone()),
        ..policy.clone()
    }
}
