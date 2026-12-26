//! Listing one folder, or walking a tree for files.

use std::path::{Path, PathBuf};

use fl_base::{Abort, Result, task};
use fl_events::ToolResult;
use fl_ports::ToolContext;
use fl_tool_util::{SearchContext, can_read_search_path, display_path, resolve_tool_path};

use super::pattern::PathGlob;
use super::results::{MAX_COLLECT, finish};
use super::{GlobArgs, Ignores, Mode};
use crate::support::{Cancel, Target, failed, target};
use crate::walk::{SECRET_GLOBS, WalkOptions, relative, walker};

const IGNORED: &[&str] = &[
    ".git",
    ".flecten",
    ".liquid",
    ".flecten-migration",
    ".flecten-scratch",
    ".kilo",
];
const GENERATED: &[&str] = &[
    "node_modules",
    "dist",
    "release",
    "vendor",
    "build",
    "coverage",
    ".cache",
    "__pycache__",
    ".venv",
    "venv",
    "cache",
];
const ABORTED: &str = "Glob aborted";

fn skipped(path: &str, generated: bool) -> bool {
    path.split('/')
        .any(|part| IGNORED.contains(&part) || (!generated && GENERATED.contains(&part)))
}

pub(super) async fn run(args: GlobArgs, context: ToolContext) -> Result<ToolResult> {
    let root = resolve_tool_path(&context.cwd, args.path.as_deref().unwrap_or("."));
    let label = args.path.as_deref().unwrap_or(".");
    match target(&root) {
        Target::Missing => return Ok(failed(format!("Path not found: {label}"))),
        Target::File | Target::Other => {
            return Ok(failed(format!(
                "{label} is a file; glob searches directories"
            )));
        }
        Target::Directory => {}
    }
    let search = SearchContext::from(&context);
    let prefix = display_path(&context.cwd, &root);
    let joined = |path: &str| {
        if prefix == "." {
            path.to_owned()
        } else {
            format!("{prefix}/{path}")
        }
    };

    if args.mode == Some(Mode::Entries) {
        let glob = PathGlob::new(&args.pattern)?;
        let mut ignores = Ignores::new(&context.cwd);
        let mut results = Vec::new();
        for entry in fl_base::fs::read_dir_sorted(&root)? {
            if context.signal.is_aborted() {
                return Ok(failed(ABORTED));
            }
            let name = &entry.name;
            let directory = entry.kind == fl_base::fs::EntryKind::Dir;
            if (!args.hidden && name.starts_with('.'))
                || skipped(name, args.include_generated)
                || !glob.matches(name)
                || ignores.ignored(&joined(name), directory)
                || !can_read_search_path(&search, &entry.path, "glob").await
            {
                continue;
            }
            results.push(format!(
                "{}{}",
                joined(name),
                if directory { "/" } else { "" }
            ));
        }
        return Ok(finish(&args, &context.cwd, results, false));
    }

    let glob = PathGlob::any_depth(&args.pattern)?;
    let cancel = Cancel::of(&context.signal);
    let (found, capped) = task::blocking(
        "glob",
        Box::new({
            let (root, signal) = (root.clone(), cancel.0.clone());
            let (hidden, generated) = (args.hidden, args.include_generated);
            move || list(&root, hidden, generated, &glob, &signal)
        }),
    )
    .await?;
    let verify = search.permissions.is_some() || search.sandbox.is_some();
    let mut results = Vec::with_capacity(found.len());
    for (path, full) in found {
        if verify && !can_read_search_path(&search, &full, "glob").await {
            continue;
        }
        results.push(joined(&path));
    }
    if context.signal.is_aborted() {
        return Ok(failed(ABORTED));
    }
    Ok(finish(&args, &context.cwd, results, capped))
}

/// Matching files below `root`, and whether the list was cut at its size limit.
fn list(
    root: &Path,
    hidden: bool,
    generated: bool,
    glob: &PathGlob,
    signal: &Abort,
) -> Result<(Vec<(String, PathBuf)>, bool)> {
    let mut excludes: Vec<String> = IGNORED
        .iter()
        .map(|name| format!("!**/{name}/**"))
        .collect();
    excludes.extend(SECRET_GLOBS.iter().map(|glob| (*glob).to_owned()));
    if !generated {
        excludes.extend(GENERATED.iter().map(|name| format!("!**/{name}/**")));
    }
    let options = WalkOptions {
        hidden,
        glob: None,
        excludes,
        file_type: None,
    };
    let mut builder = walker(root, &options)?;
    builder.sort_by_file_name(Ord::cmp);
    let mut found = Vec::new();
    let mut bytes = 0;
    for entry in builder.build().filter_map(|entry| entry.ok()) {
        signal.check()?;
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let path = relative(root, entry.path());
        bytes += path.len() + 3;
        if bytes > MAX_COLLECT {
            return Ok((found, true));
        }
        if !skipped(&path, generated) && glob.matches(&path) {
            found.push((path, entry.into_path()));
        }
    }
    Ok((found, false))
}
