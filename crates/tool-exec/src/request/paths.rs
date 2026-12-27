//! The files and folders a call names.

use std::path::{Path, PathBuf};

use fl_base::json::JsonObject;
use fl_base::paths::{canonical_path, home_dir, resolve};
use fl_base::{Error, Result};
use fl_events::approval::PermissionAction;
use fl_policy::{implied_paths, shell_paths};
use fl_ports::ToolContext;
use serde_json::Value;

use crate::path_locks::patch_paths;
use crate::paths::{absolute, text};

/// A path as the call has it and where it leads from the project.
pub(super) struct NamedPath {
    pub name: String,
    pub path: PathBuf,
}

impl NamedPath {
    fn found(path: PathBuf) -> Self {
        Self {
            name: text(&path),
            path,
        }
    }
}

fn string<'a>(args: &'a JsonObject, name: &str) -> Option<&'a str> {
    args.get(name)?.as_str()
}

fn strings<'a>(args: &'a JsonObject, name: &str) -> impl Iterator<Item = &'a str> {
    let list = args.get(name).and_then(Value::as_array);
    list.into_iter().flatten().filter_map(Value::as_str)
}

/// The folder a shell call starts in. A terminal that runs keeps its own, whatever `cwd` says.
pub(super) fn shell_folder(tool: &str, args: &JsonObject, context: &ToolContext) -> PathBuf {
    let is_terminal = tool == "terminal"
        || (tool == "bash"
            && (args.get("interactive") == Some(&Value::Bool(true))
                || string(args, "op") == Some("write")));
    let running = context.terminals.as_ref().filter(|_| is_terminal);
    let running = running
        .and_then(|terminals| terminals.get(string(args, "id").unwrap_or("default")))
        .map(|session| session.snapshot())
        .filter(|snapshot| snapshot.running);
    match running {
        Some(snapshot) => PathBuf::from(snapshot.cwd),
        None => absolute(&context.cwd, string(args, "cwd").unwrap_or(".")),
    }
}

/// The folder of a shell call, the paths its command names and the files it has to make.
pub(super) fn shell_call_paths(
    tool: &str,
    args: &JsonObject,
    command: Option<&str>,
    folder: &Path,
) -> Vec<NamedPath> {
    let outputs = args
        .get("expectedOutputs")
        .and_then(Value::as_array)
        .filter(|_| tool == "bash");
    let outputs = outputs
        .into_iter()
        .flatten()
        .filter_map(|output| output.get("path")?.as_str());
    std::iter::once(folder.to_owned())
        .chain(
            command
                .into_iter()
                .flat_map(|line| shell_paths(line, folder)),
        )
        .chain(outputs.map(|path| absolute(folder, path)))
        .map(NamedPath::found)
        .collect()
}

/// The paths a built-in tool uses. Fails when a patch cannot be read.
pub(super) fn file_call_paths(
    tool: &str,
    args: &JsonObject,
    context: &ToolContext,
) -> Result<Vec<NamedPath>> {
    let names: Vec<String> = match tool {
        "context" => {
            let pages = resolve(&context.log_dir.join("../pages"));
            return Ok(vec![NamedPath::found(pages)]);
        }
        "memory" => vec![".flecten/memory.json".into()],
        // Paths of an Atlas are relative to a space of it, not to the project.
        "atlas" => Vec::new(),
        "apply_patch" => {
            patch_paths(string(args, "patch").unwrap_or_default()).map_err(Error::invalid)?
        }
        "generate_image" => std::iter::once(string(args, "path").unwrap_or("generated-images"))
            .chain(strings(args, "images"))
            .chain(string(args, "mask"))
            .map(str::to_owned)
            .collect(),
        "send_file" if args.get("paths").is_some_and(Value::is_array) => {
            strings(args, "paths").map(str::to_owned).collect()
        }
        "browser_network" if string(args, "saveTo").is_some() => string(args, "saveTo")
            .map(str::to_owned)
            .into_iter()
            .collect(),
        _ => match string(args, "path") {
            Some(path) => vec![path.to_owned()],
            None if matches!(tool, "grep" | "glob") => vec![".".into()],
            None => Vec::new(),
        },
    };
    Ok(names
        .into_iter()
        .map(|name| NamedPath {
            path: absolute(&context.cwd, &name),
            name,
        })
        .collect())
}

/// Each path as named and with its links followed, so that a link in the workspace cannot hide
/// where it leads.
pub(super) fn resources(paths: &[NamedPath]) -> Result<Vec<PathBuf>> {
    let mut resources: Vec<PathBuf> = Vec::new();
    for NamedPath { path, .. } in paths {
        for path in [path.clone(), canonical_path(path)?] {
            if !resources.contains(&path) {
                resources.push(path);
            }
        }
    }
    Ok(resources)
}

/// Whether commands of this chat do not see the closed places, so that a program that stands on one
/// has to ask for it. macOS opens only named folders, and Lines have rules of their own.
fn hides_closed_places(context: &ToolContext) -> bool {
    let sandbox = context.boundary.os_sandbox.as_ref();
    let owner = Some(context.owner_session());
    let engine = context.permissions.as_ref();
    cfg!(target_os = "linux")
        && sandbox.is_some_and(|sandbox| sandbox.enabled && !sandbox.closed_paths.is_empty())
        && engine.is_none_or(|engine| engine.lines_policy(owner).is_none())
}

/// The paths a call of this action names.
pub(super) fn call_paths(
    action: PermissionAction,
    tool: &str,
    args: &JsonObject,
    command: Option<&str>,
    folder: &Path,
    context: &ToolContext,
) -> Result<Vec<NamedPath>> {
    match action {
        PermissionAction::Shell => {
            let mut paths = shell_call_paths(tool, args, command, folder);
            let implied = command.filter(|_| hides_closed_places(context));
            let implied = implied.map(|command| implied_paths(command, &home_dir()));
            paths.extend(implied.into_iter().flatten().map(NamedPath::found));
            Ok(paths)
        }
        _ => file_call_paths(tool, args, context),
    }
}
