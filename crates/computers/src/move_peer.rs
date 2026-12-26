//! `/api/computer/moves/<id>[/folder|/<file>]` for a computer that added this one, and the folder
//! made for a chat that comes without one.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::response::Response;
use fl_base::paths::{home_dir, remove_project};
use fl_base::{BoxFuture, Error, Result, codes, fs};
use fl_daemon_core::{ProblemCode, allow, body, json, not_found, query, refuse};
use fl_move::{bare, folder_record, move_error, moves_dir, new_folder, remember_folder};
use fl_proto_services::moves::{MoveErrorCode, MoveFileName, move_id};
use serde_json::{Value, json as value};

use crate::move_files::{append, read_chunk, size_of};

const GIT: Duration = Duration::from_secs(30);

/// Ends what runs in a folder before it is removed.
pub type CloseFolder = Arc<dyn Fn(PathBuf) -> BoxFuture<'static, Result<()>> + Send + Sync>;

async fn made(profile: &Path, id: &str) -> Result<Option<PathBuf>> {
    let path = folder_record(profile, id)?;
    let Ok(text) = tokio::fs::read_to_string(&path).await else {
        return Ok(None);
    };
    let record: Value = serde_json::from_str(&text)?;
    match record["cwd"].as_str() {
        Some(cwd) if !cwd.is_empty() => Ok(Some(cwd.into())),
        _ => Err(Error::invalid("The folder record names no folder.")),
    }
}

/// A plain folder name out of the path the chat had elsewhere.
pub(crate) fn folder_name(path: &str) -> String {
    let base = path
        .split(['/', '\\'])
        .rfind(|part| !part.is_empty())
        .unwrap_or_default();
    let mut name = String::new();
    let mut replaced = false;
    for c in base.chars() {
        let kept = c.is_alphanumeric()
            || unicode_normalization::char::is_combining_mark(c)
            || " ._-".contains(c);
        if kept {
            name.push(c);
        } else if !replaced {
            name.push('-');
        }
        replaced = !kept;
    }
    let name = name.trim_start_matches([' ', '.', '-']);
    let name = crate::util::head(name.trim_end_matches([' ', '.']), 80);
    if name.is_empty() {
        "project".to_owned()
    } else {
        name
    }
}

async fn git_init(cwd: &Path) -> Result<()> {
    let mut command = tokio::process::Command::new("git");
    command
        .args(["init", "-q"])
        .current_dir(cwd)
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null());
    let missing = || move_error(MoveErrorCode::NoGit, "git is missing on this computer.");
    match tokio::time::timeout(GIT, command.output()).await {
        Ok(Ok(output)) if output.status.success() => Ok(()),
        Ok(Ok(output)) => Err(Error::internal(format!(
            "git init failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))),
        Ok(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => Err(missing()),
        Ok(Err(error)) => Err(error.into()),
        Err(_) => Err(Error::internal("git init did not finish in time")),
    }
}

/// A new, trusted repository in `~/Flecten` for a chat that comes without a folder here.
pub(crate) async fn make_folder(profile: &Path, id: &str, source: &str) -> Result<PathBuf> {
    if let Some(known) = made(profile, id).await? {
        return Ok(known);
    }
    let root = home_dir().join("Flecten");
    tokio::fs::create_dir_all(&root).await?;
    let cwd = new_folder(&root.join(folder_name(source)))?;
    if let Err(error) = git_init(&cwd).await {
        let _ = tokio::fs::remove_dir_all(&cwd).await;
        return Err(error);
    }
    let record = value!({ "cwd": cwd }).to_string();
    fs::write_atomic(
        &folder_record(profile, id)?,
        record.into_bytes(),
        Some(0o600),
        &fl_base::Abort::new(),
    )
    .await?;
    remember_folder(profile, &cwd).await?;
    Ok(cwd)
}

async fn gone(removal: std::io::Result<()>) -> Result<()> {
    match removal {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// Takes away a folder made for a move that failed, unless something is in it by now. `close` ends
/// what runs in it first: a runtime left there would write the folder back.
pub(crate) async fn remove_folder(
    profile: &Path,
    id: &str,
    close: Option<&CloseFolder>,
) -> Result<()> {
    let Some(cwd) = made(profile, id).await? else {
        return Ok(());
    };
    if bare(&cwd).unwrap_or(false) {
        if let Some(close) = close {
            close(cwd.clone()).await?;
        }
        gone(tokio::fs::remove_dir_all(&cwd).await).await?;
        remove_project(profile, &cwd)?;
    }
    gone(tokio::fs::remove_file(folder_record(profile, id)?).await).await
}

pub(crate) async fn remove_package(profile: &Path, id: &str) -> Result<()> {
    gone(tokio::fs::remove_dir_all(moves_dir(profile, id)?).await).await
}

/// Unpacking needs the bundle, the objects out of it and the checkout.
pub(crate) fn has_space(profile: &Path, bytes: u64) -> Result<bool> {
    Ok(available(profile)? >= bytes.saturating_mul(3))
}

#[cfg(unix)]
fn available(path: &Path) -> Result<u64> {
    let disk = rustix::fs::statvfs(path)
        .map_err(|error| Error::new(codes::IO, format!("cannot read the disk: {error}")))?;
    Ok(disk.f_bavail.saturating_mul(disk.f_frsize))
}

#[cfg(windows)]
fn available(path: &Path) -> Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            path: *const u16,
            available: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut available = 0;
    // SAFETY: the path is terminated and the unused outputs may be null.
    let done = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if done == 0 {
        return Err(Error::new(codes::IO, "cannot read the disk"));
    }
    Ok(available)
}

/// What the route needs from the daemon.
pub struct MovesRoute {
    pub profile: PathBuf,
    /// The folders of this computer changed.
    pub changed: Arc<dyn Fn() + Send + Sync>,
    pub close: CloseFolder,
}

fn invalid() -> Error {
    refuse(422, ProblemCode::InvalidRemote, "invalid request body")
}

/// Answers a request below `/api/computer/moves`.
pub fn moves_route(
    request: Request,
    target: Option<String>,
    part: Option<String>,
    route: MovesRoute,
) -> BoxFuture<'static, Result<Response>> {
    Box::pin(async move {
        let id = target
            .filter(|id| move_id(id, "", "id").is_ok())
            .ok_or_else(not_found)?;
        let profile = route.profile.as_path();
        match part.as_deref() {
            None => {
                allow(&request, &["POST", "DELETE"])?;
                if request.method() == "POST" {
                    let bytes = body(request).await?["bytes"].as_u64().ok_or_else(invalid)?;
                    return Ok(json(200, &value!({ "ok": has_space(profile, bytes)? })));
                }
                let failed = query(&request, "failed").as_deref() == Some("1");
                remove_package(profile, &id).await?;
                if failed {
                    remove_folder(profile, &id, Some(&route.close)).await?;
                }
                (route.changed)();
                Ok(json(200, &value!({ "ok": true })))
            }
            Some("folder") => {
                allow(&request, &["POST"])?;
                let body = body(request).await?;
                let name = body["name"]
                    .as_str()
                    .filter(|name| (1..=4096).contains(&fl_base::utf16::len(name)))
                    .ok_or_else(invalid)?;
                let cwd = make_folder(profile, &id, name).await?;
                (route.changed)();
                Ok(json(200, &value!({ "cwd": cwd })))
            }
            Some(part) => {
                let file = MoveFileName::ALL
                    .iter()
                    .find(|name| name.as_str() == part)
                    .ok_or_else(not_found)?;
                // A missing offset counts as the start.
                let offset = match query(&request, "offset") {
                    None => 0,
                    Some(text) if text.trim().is_empty() => 0,
                    Some(text) => text.trim().parse::<u64>().map_err(|_| not_found())?,
                };
                allow(&request, &["GET", "PUT"])?;
                let path = moves_dir(profile, &id)?.join(file.as_str());
                if request.method() == "PUT" {
                    let pieces = request.into_body().into_data_stream();
                    let (ok, size) = append(&path, offset, pieces).await?;
                    let status = if ok { 200 } else { 409 };
                    return Ok(json(status, &value!({ "size": size })));
                }
                if size_of(&path).await == 0 {
                    return Err(not_found());
                }
                let mut response = Response::new(Body::from(read_chunk(&path, offset).await?));
                let headers = response.headers_mut();
                headers.insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/octet-stream"),
                );
                headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
                Ok(response)
            }
        }
    })
}
