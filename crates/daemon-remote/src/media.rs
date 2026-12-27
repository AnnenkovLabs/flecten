//! Images, SVG, PDF, video and audio of a folder, with HTTP ranges: the `flecten-media` scheme.

use std::io::SeekFrom;
use std::path::{Path, PathBuf};

use axum::http::{HeaderValue, header};
use axum::response::Response;
use fl_base::paths::{resolve_from, resolve_state_root};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::files::{file_response, text_response};

const PROTECTED_ROOTS: [&str; 4] = [".git", ".flecten", ".liquid", ".flecten-migration"];
const MAX_SESSION_IMAGE_BYTES: u64 = 15 * 1024 * 1024;

pub(crate) struct MediaRequest<'a> {
    /// `session` or `workspace`.
    pub host: &'a str,
    pub query: &'a str,
    pub head: bool,
    pub range: Option<String>,
}

fn param(query: &str, name: &str) -> String {
    url::form_urlencoded::parse(query.as_bytes())
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
        .unwrap_or_default()
}

fn mime_of(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "ogv" => "video/ogg",
        "mkv" => "video/x-matroska",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "opus" => "audio/opus",
        "weba" => "audio/webm",
        _ => return None,
    })
}

/// The type of a file without a known extension, from its first bytes.
pub(crate) fn sniff(head: &[u8]) -> Option<&'static str> {
    let at = |from: usize, bytes: &[u8]| head.get(from..from + bytes.len()) == Some(bytes);
    if at(0, b"%PDF-") {
        Some("application/pdf")
    } else if at(0, b"\x89PNG") {
        Some("image/png")
    } else if at(0, b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if head.len() >= 6 && at(0, b"GIF8") {
        Some("image/gif")
    } else if at(0, b"RIFF") && at(8, b"WEBP") {
        Some("image/webp")
    } else if at(4, b"ftyp") && (at(8, b"avif") || at(8, b"avis")) {
        Some("image/avif")
    } else {
        None
    }
}

async fn sniff_file(path: &Path) -> Option<&'static str> {
    let file = tokio::fs::File::open(path).await.ok()?;
    let mut head = Vec::new();
    file.take(16).read_to_end(&mut head).await.ok()?;
    sniff(&head)
}

/// The first range of a `Range` header: `None` to send it all, `Err` when it cannot be met.
pub(crate) fn byte_range(header: &str, size: u64) -> Option<Result<(u64, u64), ()>> {
    let spec = header.strip_prefix("bytes=")?.split(',').next()?.trim();
    let (start, end) = spec.split_once('-')?;
    let number = |text: &str| text.trim().parse::<u64>().map_err(|_| ());
    let range = || {
        let (start, end) = if start.trim().is_empty() {
            let suffix = number(end)?;
            if suffix == 0 {
                return Err(());
            }
            (size.saturating_sub(suffix), size.saturating_sub(1))
        } else if end.trim().is_empty() {
            (number(start)?, size.saturating_sub(1))
        } else {
            (number(start)?, number(end)?)
        };
        if size == 0 || start >= size || end < start {
            return Err(());
        }
        Ok((start, end.min(size - 1)))
    };
    Some(range())
}

fn set(response: &mut Response, name: header::HeaderName, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        response.headers_mut().insert(name, value);
    }
}

/// Sends `length` bytes of the file from `start`, or only the headers.
async fn send(path: &Path, status: u16, start: u64, length: u64, head: bool) -> Response {
    let mut file = match tokio::fs::File::open(path).await {
        Ok(file) => file,
        Err(_) => return text_response(404, "Not found"),
    };
    if file.seek(SeekFrom::Start(start)).await.is_err() {
        return text_response(404, "Not found");
    }
    let mut response = file_response(status, file, length);
    if head {
        *response.body_mut() = axum::body::Body::empty();
    }
    response
}

async fn session_media(cwd: &str, request: &MediaRequest<'_>) -> Response {
    let session = param(request.query, "sessionId");
    let id = param(request.query, "id");
    let lower_hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    if !fl_ports::is_session_id(&session)
        || session.len() > 200
        || id.len() != 64
        || !id.bytes().all(lower_hex)
    {
        return text_response(400, "Bad request");
    }
    let folder = resolve_state_root(Path::new(cwd))
        .join("sessions")
        .join(&session)
        .join("attachments");
    let candidate = folder.join(format!("{id}.bin"));
    let size = match tokio::fs::symlink_metadata(&candidate).await {
        Ok(meta) if meta.is_file() && meta.len() > 0 && meta.len() <= MAX_SESSION_IMAGE_BYTES => {
            meta.len()
        }
        _ => return text_response(404, "Not found"),
    };
    let real = |path: PathBuf| tokio::fs::canonicalize(path);
    let (Ok(folder), Ok(target)) = (real(folder).await, real(candidate).await) else {
        return text_response(404, "Not found");
    };
    if !target.starts_with(&folder) {
        return text_response(403, "Forbidden");
    }
    let Some(mime) = sniff_file(&target)
        .await
        .filter(|mime| mime.starts_with("image/"))
    else {
        return text_response(415, "Unsupported media type");
    };
    let mut response = send(&target, 200, 0, size, request.head).await;
    set(&mut response, header::CONTENT_TYPE, mime);
    set(
        &mut response,
        header::CACHE_CONTROL,
        "private, max-age=3600",
    );
    set(&mut response, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(&mut response, header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
    response
}

fn protected(root: &Path, target: &Path) -> bool {
    let top = target
        .strip_prefix(root)
        .ok()
        .and_then(|relative| relative.components().next())
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .unwrap_or_default();
    let top = if cfg!(windows) {
        top.to_lowercase()
    } else {
        top
    };
    PROTECTED_ROOTS.contains(&top.as_str())
}

/// Answers `flecten-media://session` and `flecten-media://workspace` for the folder `cwd`.
/// `personal` is the person's Atlas: it lies outside every workspace, and only its pictures go out.
pub(crate) async fn workspace_media(
    cwd: &str,
    personal: &Path,
    request: MediaRequest<'_>,
) -> Response {
    match request.host {
        "session" => return session_media(cwd, &request).await,
        "workspace" => {}
        _ => return text_response(404, "Not found"),
    }
    let asked = param(request.query, "path");
    if asked.is_empty() || asked.len() > 4096 || asked.contains('\0') {
        return text_response(400, "Bad request");
    }
    let Ok(root) = tokio::fs::canonicalize(cwd).await else {
        return text_response(404, "Not found");
    };
    let Ok(target) = tokio::fs::canonicalize(resolve_from(&root, Path::new(&asked))).await else {
        return text_response(404, "Not found");
    };
    let own = !target.starts_with(&root) || protected(&root, &target);
    if own
        && !tokio::fs::canonicalize(personal)
            .await
            .is_ok_and(|personal| target.starts_with(personal))
    {
        return text_response(403, "Forbidden");
    }
    let size = match tokio::fs::metadata(&target).await {
        Ok(meta) if meta.is_file() => meta.len(),
        _ => return text_response(404, "Not found"),
    };
    let mime = match mime_of(&target) {
        Some(mime) => mime,
        None => match sniff_file(&target).await {
            Some(mime) => mime,
            None => return text_response(415, "Unsupported media type"),
        },
    };
    if own && !mime.starts_with("image/") {
        return text_response(415, "Unsupported media type");
    }
    let range = request
        .range
        .as_deref()
        .and_then(|range| byte_range(range, size));
    let mut response = match range {
        Some(Err(())) => {
            let mut refused = text_response(416, "Range not satisfiable");
            set(
                &mut refused,
                header::CONTENT_RANGE,
                &format!("bytes */{size}"),
            );
            return refused;
        }
        Some(Ok((start, end))) => {
            let mut part = send(&target, 206, start, end - start + 1, request.head).await;
            set(
                &mut part,
                header::CONTENT_RANGE,
                &format!("bytes {start}-{end}/{size}"),
            );
            part
        }
        None => send(&target, 200, 0, size, request.head).await,
    };
    set(&mut response, header::CONTENT_TYPE, mime);
    set(&mut response, header::ACCEPT_RANGES, "bytes");
    set(&mut response, header::CACHE_CONTROL, "no-store");
    set(&mut response, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    if mime == "image/svg+xml" {
        set(&mut response, header::CONTENT_SECURITY_POLICY, "sandbox");
    }
    response
}
