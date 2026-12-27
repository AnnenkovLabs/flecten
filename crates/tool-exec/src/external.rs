//! Folders outside the project: which ones a call needs and which ones are open to it.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use fl_base::json::JsonObject;
use fl_base::paths::{canonical_path, is_inside};
use fl_base::{BoxFuture, Error, KeyedSerializer, Result, Turn};
use fl_events::approval::{PermissionAction, PermissionRequest, ToolSafety};
use fl_ports::{ExecutionBoundary, LinesPolicy, OsSandbox, ToolContext, permission_path};

use crate::paths::text;

/// The nearest folder that exists, so that a mount can enforce exactly what the user was shown.
fn directory_for(path: &Path) -> Result<PathBuf> {
    let mut current = path;
    loop {
        match std::fs::metadata(current) {
            Ok(info) if info.is_dir() => break,
            Err(error)
                if !matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
            {
                return Err(Error::file("resolve", path, error));
            }
            _ => {}
        }
        match current.parent() {
            Some(parent) => current = parent,
            None => break,
        }
    }
    canonical_path(current)
}

/// The folders outside the project a request needs, without those inside another one of them.
pub(crate) fn external_directories(
    request: &PermissionRequest,
    context: &ToolContext,
) -> Result<Vec<PathBuf>> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for path in request.paths.iter().map(Path::new) {
        if is_inside(&context.cwd, path, &[]) {
            continue;
        }
        let root = directory_for(path)?;
        if !roots.contains(&root) {
            roots.push(root);
        }
    }
    let is_nested = |root: &PathBuf| {
        let mut others = roots.iter().filter(|other| *other != root);
        others.any(|other| is_inside(other, root, &[]))
    };
    Ok(roots
        .iter()
        .filter(|root| !is_nested(root))
        .cloned()
        .collect())
}

/// The question whether the tool of `request` may use the folder `path`.
pub(crate) fn external_request(request: &PermissionRequest, path: &Path) -> PermissionRequest {
    let folder = text(path);
    let inside = request.paths.iter();
    let inside = inside.filter(|resource| is_inside(path, Path::new(resource), &[]));
    let mut external =
        PermissionRequest::new(PermissionAction::ExternalPath, &request.tool, &request.cwd);
    external.paths = std::iter::once(&folder).chain(inside).cloned().collect();
    external.path = Some(folder.clone());
    external.target = Some(folder);
    external.safety = Some(ToolSafety::Bounded);
    external.session_id = request.session_id.clone();
    external.actor = request.actor.clone();
    external.reason = request.reason.clone();
    let target = request.target.clone().unwrap_or_default();
    external.args = Some(JsonObject::from_iter([
        ("access".to_owned(), "read_write".into()),
        ("operation".to_owned(), request.tool.clone().into()),
        ("requestedTarget".to_owned(), target.into()),
    ]));
    external
}

/// The context with the folders open now: those granted to the session and those of this call.
/// Called after every approval and right before the call runs.
pub(crate) fn with_external_access(context: &ToolContext) -> ToolContext {
    let mut result = context.clone();
    let cwd = text(&context.cwd);
    let owner = context.owner_session();
    let engine = context.permissions.as_ref();
    let granted = engine.map_or_else(Vec::new, |engine| engine.external_roots(Some(owner), &cwd));
    let mut open: Vec<PathBuf> = granted
        .iter()
        .map(|root| permission_path(root, &context.cwd))
        .chain(context.authorized_external_paths.iter().cloned())
        .collect();
    open.sort();
    open.dedup();
    result.boundary.sandbox = context.boundary.sandbox.as_ref().map(|sandbox| {
        if sandbox.external_paths() == open {
            sandbox.clone()
        } else {
            sandbox.with_external_paths(&open)
        }
    });
    if let Some(sandbox) = &mut result.boundary.os_sandbox {
        let sandbox = Arc::make_mut(sandbox);
        let denied = engine.map_or_else(Vec::new, |engine| engine.external_denied_roots(&cwd));
        extend(&mut sandbox.read_denied_paths, denied);
        extend(&mut sandbox.writable_paths, open.iter().cloned());
        if let Some(lines) = engine.and_then(|engine| engine.lines_policy(Some(owner))) {
            open_for_lines(sandbox, &*lines);
        }
    }
    result.authorized_external_paths = Arc::new(open);
    result
}

/// The context a tool gets. The boundary it reads while it runs has the same folders open.
pub(crate) fn with_open_folders(context: &ToolContext) -> ToolContext {
    let mut result = with_external_access(context);
    if let Some(read) = result.security.take() {
        let call = result.clone();
        result.security = Some(Arc::new(move || {
            let boundary = read();
            with_external_access(&ToolContext {
                boundary,
                ..call.clone()
            })
            .boundary
        }));
    }
    result
}

/// Commands of a line may write anywhere on the computer but in its critical places.
fn open_for_lines(sandbox: &mut OsSandbox, lines: &dyn LinesPolicy) {
    // Saved projects are named so that their protected files (.env, .git, secrets.json) get the
    // same entries as those of the current workspace. shortcut: a project nobody saved is covered
    // only by the critical places and by the name rule of the file tools.
    let projects = lines.projects().into_iter().filter(|root| {
        let request = PermissionRequest::new(PermissionAction::Write, "write", root);
        lines.refuse(&request, Path::new(root)).is_none()
    });
    let writable = std::iter::once("/".to_owned())
        .chain(lines.writable())
        .chain(projects);
    extend(&mut sandbox.writable_paths, writable);
    extend(&mut sandbox.read_only_paths, lines.read_only());
    extend(&mut sandbox.read_denied_paths, lines.closed());
    // A line has a list of its own, which nothing opens.
    sandbox.closed_paths.clear();
}

/// Adds the paths that are not there yet.
fn extend<P: Into<PathBuf>>(paths: &mut Vec<PathBuf>, more: impl IntoIterator<Item = P>) {
    for path in more.into_iter().map(Into::into) {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
}

/// The context with the boundary in force now, for a call or a part of one.
pub(crate) fn refreshed(context: &ToolContext) -> ToolContext {
    let boundary: ExecutionBoundary = context.current_boundary();
    ToolContext {
        boundary,
        ..context.clone()
    }
}

/// Lets one call at a time ask for a folder, so that calls of a turn share one answer. An answer
/// for once makes the next call ask again.
pub(crate) fn directory_turn(
    context: &ToolContext,
    path: &Path,
) -> BoxFuture<'static, Result<Turn>> {
    static ASKED: LazyLock<KeyedSerializer> = LazyLock::new(KeyedSerializer::new);
    let key = format!("{}\0{}", context.owner_session(), path.display());
    ASKED.turn(&key, &context.signal)
}
