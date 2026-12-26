//! Which calls a hook listens to.

use std::path::{MAIN_SEPARATOR, Path};

use fl_base::paths::resolve_from;
use fl_events::approval::PermissionAction;
use fl_events::hooks::HookInput;
use fl_proto::hooks::{HookConfiguration, HookMatcher, HookMatcherFields};
use serde_json::Value;

const PATH_FIELDS: [&str; 7] = [
    "path",
    "file_path",
    "filePath",
    "paths",
    "source",
    "destination",
    "target",
];
const COMMAND_FIELDS: [&str; 2] = ["command", "cmd"];

/// One call as the conditions see it; a batch is one of these per tool.
struct Call<'a> {
    cwd: &'a str,
    tools: Vec<&'a str>,
    args: Option<&'a Value>,
    input: Option<&'a HookInput>,
}

fn tool_names(input: &HookInput) -> Vec<&str> {
    let permission = input.permission.as_ref().and_then(|p| p.tool.as_deref());
    let batch = input.tool_batch.iter().flat_map(|batch| &batch.tools);
    input
        .tool_name
        .as_deref()
        .into_iter()
        .chain(permission)
        .chain(batch.map(|tool| tool.name.as_str()))
        .filter(|name| !name.is_empty())
        .collect()
}

impl<'a> Call<'a> {
    fn strings(&self, fields: &[&str]) -> impl Iterator<Item = &'a str> {
        let args = self.args.and_then(Value::as_object);
        fields
            .iter()
            .filter_map(move |field| args?.get(*field))
            .flat_map(|value| match value {
                Value::Array(items) => items.iter().filter_map(Value::as_str).collect(),
                value => value.as_str().into_iter().collect::<Vec<_>>(),
            })
    }

    fn paths(&self) -> Vec<String> {
        let target = self.input.and_then(|input| input.target.as_deref());
        let permission = self
            .input
            .and_then(|input| input.permission.as_ref())
            .and_then(|p| {
                let on_files = matches!(
                    p.action,
                    PermissionAction::Read
                        | PermissionAction::Write
                        | PermissionAction::ExternalPath
                );
                p.target.as_deref().filter(|_| on_files)
            });
        let extra = target
            .into_iter()
            .chain(permission)
            .filter(|path| !path.is_empty());
        self.strings(&PATH_FIELDS)
            .chain(extra)
            .map(|path| absolute(self.cwd, path))
            .collect()
    }

    fn commands(&self) -> Vec<&'a str> {
        let permission = self
            .input
            .and_then(|input| input.permission.as_ref())
            .and_then(|p| {
                let target = p.target.as_deref().filter(|target| !target.is_empty());
                target.filter(|_| p.action == PermissionAction::Shell)
            });
        self.strings(&COMMAND_FIELDS).chain(permission).collect()
    }

    fn satisfies(&self, matcher: &HookMatcherFields) -> bool {
        if let Some(tool) = matcher.tool.as_deref()
            && tool != "*"
            && !self.tools.contains(&tool)
        {
            return false;
        }
        if let Some(path) = &matcher.path {
            let expected = absolute(self.cwd, path);
            if !self.paths().contains(&expected) {
                return false;
            }
        }
        if let Some(prefix) = &matcher.path_prefix {
            let expected = absolute(self.cwd, prefix);
            let base = expected.strip_suffix(MAIN_SEPARATOR).unwrap_or(&expected);
            let inside = |path: &String| {
                path.strip_prefix(base)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(MAIN_SEPARATOR))
            };
            if !self.paths().iter().any(inside) {
                return false;
            }
        }
        if let Some(command) = &matcher.command
            && !self.commands().contains(&command.as_str())
        {
            return false;
        }
        if let Some(prefix) = &matcher.command_prefix {
            let base = prefix.trim_end();
            let starts = |command: &&str| {
                command
                    .strip_prefix(base)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
            };
            if !self.commands().iter().any(starts) {
                return false;
            }
        }
        true
    }
}

fn absolute(cwd: &str, path: &str) -> String {
    resolve_from(Path::new(cwd), Path::new(path))
        .to_string_lossy()
        .into_owned()
}

/// Whether the matcher of a hook fits the input of an event.
pub fn hook_matches(hook: &HookConfiguration, input: &HookInput) -> bool {
    match &hook.matcher {
        HookMatcher::Pattern(pattern) => {
            pattern == "*" || tool_names(input).contains(&pattern.as_str())
        }
        HookMatcher::Fields(fields) => match &input.tool_batch {
            Some(batch) => batch.tools.iter().any(|tool| {
                Call {
                    cwd: &input.cwd,
                    tools: vec![&tool.name],
                    args: tool.args.as_ref(),
                    input: None,
                }
                .satisfies(fields)
            }),
            None => Call {
                cwd: &input.cwd,
                tools: tool_names(input),
                args: input.tool_args.as_ref(),
                input: Some(input),
            }
            .satisfies(fields),
        },
    }
}
