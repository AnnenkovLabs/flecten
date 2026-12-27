//! The UI over the remote listener, and what a paired device uploads into a folder.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::response::Response;
use fl_base::paths::resolve_state_root;
use fl_base::{Result, hash, task};
use fl_daemon_core::{ProblemCode, header as request_header, json, refuse};
use fl_proto_services::remote::REMOTE_UPLOAD_MAX_BYTES;
use futures_util::StreamExt;
use tokio_util::io::ReaderStream;

/// The folder that holds `ui/dist` and `shell` of this installation.
pub(crate) fn resource_root() -> PathBuf {
    let binary = std::env::current_exe().unwrap_or_default();
    let beside = binary.parent().unwrap_or(Path::new("."));
    let unpacked = beside.join("app.asar.unpacked");
    if unpacked.exists() {
        return unpacked;
    }
    beside
        .ancestors()
        .find(|folder| folder.join("shell").is_dir() || folder.join("ui/dist").is_dir())
        .unwrap_or_else(|| beside.parent().unwrap_or(beside))
        .to_path_buf()
}

fn hex_digit(byte: u8) -> Option<u8> {
    char::from(byte)
        .to_digit(16)
        .and_then(|digit| u8::try_from(digit).ok())
}

/// Percent decoding that refuses a broken escape or bytes that are no UTF-8.
pub(crate) fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = text.bytes();
    let mut decoded = Vec::with_capacity(text.len());
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = hex_digit(bytes.next()?)?;
            let low = hex_digit(bytes.next()?)?;
            decoded.push(high * 16 + low);
        } else {
            decoded.push(byte);
        }
    }
    String::from_utf8(decoded).ok()
}

fn content_type(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default();
    match extension.to_ascii_lowercase().as_str() {
        "html" => "text/html;charset=utf-8",
        "js" | "mjs" => "text/javascript;charset=utf-8",
        "css" => "text/css;charset=utf-8",
        "json" | "map" => "application/json;charset=utf-8",
        "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        "txt" => "text/plain;charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// A response that reads a file while it is sent.
pub(crate) fn file_response(status: u16, file: tokio::fs::File, length: u64) -> Response {
    use tokio::io::AsyncReadExt;
    let mut response = Response::new(Body::from_stream(ReaderStream::new(file.take(length))));
    *response.status_mut() = axum::http::StatusCode::from_u16(status).unwrap_or_default();
    response
        .headers_mut()
        .insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    response
}

pub(crate) fn text_response(status: u16, text: &'static str) -> Response {
    let mut response = Response::new(Body::from(text));
    *response.status_mut() = axum::http::StatusCode::from_u16(status).unwrap_or_default();
    let kind = HeaderValue::from_static("text/plain;charset=utf-8");
    response.headers_mut().insert(header::CONTENT_TYPE, kind);
    response
}

fn unavailable() -> Response {
    text_response(503, "Flecten UI is unavailable")
}

/// A file of the built UI; every other path is the page itself.
pub(crate) async fn ui(pathname: &str, dir: Option<&Path>) -> Response {
    let directory = dir.map_or_else(|| resource_root().join("ui/dist"), Path::to_path_buf);
    let Ok(directory) = tokio::fs::canonicalize(directory).await else {
        return unavailable();
    };
    // The headset page asks for its files relative to its folder.
    if pathname == "/vr" {
        let mut response = text_response(308, "");
        let location = HeaderValue::from_static("/vr/");
        response.headers_mut().insert(header::LOCATION, location);
        return response;
    }
    let asked = percent_decode(pathname).unwrap_or_default();
    // Links are followed first: neither a file nor the page of a folder may lie outside.
    let inside = async |path: PathBuf| {
        let path = tokio::fs::canonicalize(path).await.ok()?;
        path.starts_with(&directory).then_some(path)
    };
    let mut found = inside(directory.join(asked.trim_start_matches('/'))).await;
    if let Some(folder) = found.take_if(|path| path.is_dir()) {
        found = inside(folder.join("index.html")).await;
    }
    let file = found
        .filter(|path| path.is_file())
        .unwrap_or_else(|| directory.join("index.html"));
    let Ok(open) = tokio::fs::File::open(&file).await else {
        return unavailable();
    };
    let Ok(length) = open.metadata().await.map(|meta| meta.len()) else {
        return unavailable();
    };
    let mut response = file_response(200, open, length);
    let cache = if file.starts_with(directory.join("assets")) {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type(&file)),
    );
    response
}

/// The body up to `limit` bytes; a longer one is refused.
pub(crate) async fn read_body(request: Request, limit: u64, too_large: &str) -> Result<Vec<u8>> {
    let mut chunks = request.into_body().into_data_stream();
    let mut bytes = Vec::new();
    while let Some(chunk) = chunks.next().await {
        let chunk =
            chunk.map_err(|_| refuse(400, ProblemCode::InvalidJson, "the body did not arrive"))?;
        if (bytes.len() + chunk.len()) as u64 > limit {
            return Err(refuse(413, ProblemCode::TooLarge, too_large));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn valid_name(name: &str) -> bool {
    let length = name.chars().count();
    (1..=120).contains(&length) && name != "." && name != ".." && !name.contains(['/', '\\', '\0'])
}

/// A file system takes 255 bytes of a name, and the sum with its dash uses 33 of them.
const NAME_BYTES: usize = 222;

/// The name cut to what fits, with its extension.
fn fitting(name: &str) -> String {
    if name.len() <= NAME_BYTES {
        return name.to_owned();
    }
    let extension = name
        .rfind('.')
        .map(|at| &name[at..])
        .filter(|extension| extension.len() < 32)
        .unwrap_or_default();
    let stem = &name[..name.floor_char_boundary(NAME_BYTES - extension.len())];
    format!("{stem}{extension}")
}

fn save(folder: &Path, name: &str, data: &[u8]) -> Result<PathBuf> {
    // Sent again, the same file is the same copy. Nothing is removed: chats read it from here later.
    let hash = hash::sha256_hex(data);
    let path = folder.join(format!("{}-{}", &hash[..32], fitting(name)));
    if fs::metadata(&path).is_ok_and(|meta| meta.len() == data.len() as u64) {
        File::options()
            .append(true)
            .open(&path)?
            .set_modified(SystemTime::now())?;
    } else {
        // Under another name first, so a copy cut short is never taken for the file.
        fs::create_dir_all(folder)?;
        let part = folder.join(format!(".{}.part", hash::uuid()));
        fs::write(&part, data)?;
        fs::rename(&part, &path)?;
    }
    Ok(path)
}

/// Keeps an uploaded file in the state folder of the project.
pub(crate) async fn upload(request: Request, cwd: &str) -> Result<Response> {
    let header_name = request_header(&request, "x-file-name").unwrap_or_default();
    let name = percent_decode(&header_name).unwrap_or(header_name);
    if !valid_name(&name)
        || request_header(&request, "content-type")
            .unwrap_or_default()
            .is_empty()
    {
        return Err(refuse(
            422,
            ProblemCode::InvalidUpload,
            "expected file name and content type",
        ));
    }
    let data = read_body(request, REMOTE_UPLOAD_MAX_BYTES, "upload exceeds 25 MiB").await?;
    let folder = resolve_state_root(Path::new(cwd)).join("remote-uploads");
    let path = task::blocking("save upload", Box::new(move || save(&folder, &name, &data))).await?;
    Ok(json(
        200,
        &serde_json::json!({ "path": path.to_string_lossy() }),
    ))
}
