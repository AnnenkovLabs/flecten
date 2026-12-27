//! One file as the window may show it: from inside the project, bounded and redacted.

use std::path::{Path, PathBuf};

use fl_base::encoding::{
    Detected, Encoding, SAMPLE_BYTES, decode_file_bytes, detect_encoding, sample_file,
};
use fl_base::redact::redact;
use fl_base::{BoxFuture, Error, Result, hash, paths};
use fl_events::media::is_pdf;
use fl_proto::file_preview::{FileTypeMeta, PreviewKind, file_type_from_path};
use serde::Serialize;

/// Bytes the viewer gets at most; the rest stays on disk and the reply says so.
/// ponytail: no paging past the first 512 KB; a huge log opens in an external editor.
pub const PREVIEW_BYTES: usize = 512 * 1024;

pub(crate) const TOO_LARGE: &str = "File exceeds 512 KB. Open it in an external editor.";

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePreview {
    /// Relative to the project, with forward slashes.
    pub path: String,
    pub size: u64,
    /// Milliseconds since 1970; with the size it tells a file without a hash apart from its last state.
    pub modified: u64,
    pub text: String,
    pub truncated: bool,
    pub binary: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<PreviewKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<&'static str>,
    /// Present only when the file can be saved without losing anything.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only_reason: Option<&'static str>,
}

fn binary_meta(path: &str, sample: &[u8]) -> FileTypeMeta {
    let meta = |kind, mime| FileTypeMeta { kind, mime };
    if sample.starts_with(b"SQLite format 3\0") {
        return meta(PreviewKind::Sqlite, "application/x-sqlite3");
    }
    if is_pdf(path, sample) {
        return meta(PreviewKind::Pdf, "application/pdf");
    }
    let text_kinds = [PreviewKind::Text, PreviewKind::Csv, PreviewKind::Svg];
    if let Some(known) = file_type_from_path(path)
        && !text_kinds.contains(&known.kind)
    {
        return known;
    }
    let image = |mime| meta(PreviewKind::Image, mime);
    if sample.len() >= 8 && sample.starts_with(b"\x89PNG") {
        image("image/png")
    } else if sample.starts_with(&[0xff, 0xd8, 0xff]) {
        image("image/jpeg")
    } else if sample.len() >= 6 && sample.starts_with(b"GIF8") {
        image("image/gif")
    } else if sample.len() >= 12 && sample.starts_with(b"RIFF") && &sample[8..12] == b"WEBP" {
        image("image/webp")
    } else {
        meta(PreviewKind::Binary, "application/octet-stream")
    }
}

pub(crate) fn read_preview(cwd: &Path, path: &str) -> Result<FilePreview> {
    let (root, target) = crate::resolve_in_project(cwd, path)?;
    let info = std::fs::metadata(&target).map_err(|error| Error::file("read", &target, error))?;
    if !info.is_file() {
        return Err(Error::invalid(format!("not a regular file: {path}")));
    }
    let shown = paths::relative_posix(&root, &target).unwrap_or_default();
    let name = crate::comparable_name(&shown);
    if name == ".flecten-migration"
        || name.starts_with(".flecten-migration/")
        || name == "secrets.json"
        || name.ends_with("/secrets.json")
    {
        return Err(Error::invalid(format!(
            "protected file cannot be previewed: {path}"
        )));
    }
    let size = info.len();
    let modified = info
        .modified()
        .ok()
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_millis() as u64);
    let bytes = sample_file(&target, size, PREVIEW_BYTES)?;
    let Detected {
        encoding,
        bom_bytes,
        binary,
    } = detect_encoding(&bytes[..bytes.len().min(SAMPLE_BYTES)]);
    let meta = binary_meta(&shown, &bytes[..bytes.len().min(1024)]);
    if binary || matches!(meta.kind, PreviewKind::Sqlite | PreviewKind::Pdf) {
        return Ok(FilePreview {
            path: shown,
            size,
            modified,
            text: String::new(),
            truncated: false,
            binary: true,
            kind: Some(meta.kind),
            mime: Some(meta.mime),
            hash: None,
            read_only_reason: Some("Binary file (read-only)."),
        });
    }
    let text_meta = file_type_from_path(&shown)
        .filter(|meta| matches!(meta.kind, PreviewKind::Svg | PreviewKind::Csv));
    let truncated = size > bytes.len() as u64;
    let mut text = match encoding {
        Encoding::Utf8 => String::from_utf8_lossy(&bytes[bom_bytes..]).into_owned(),
        _ => decode_file_bytes(&bytes).text,
    };
    // A cut in the middle of a line would show half a line as if it were the last one.
    if truncated && let Some(end) = text.rfind('\n').filter(|&end| end > 0) {
        text.truncate(end + 1);
    }
    let safe = redact(&text);
    let top = crate::comparable_name(shown.split('/').next().unwrap_or_default());
    let read_only_reason = if truncated {
        Some(TOO_LARGE)
    } else if encoding != Encoding::Utf8 {
        Some("Editing requires UTF-8 text.")
    } else if safe != text {
        Some("Secrets redacted (read-only). Edit in an external editor.")
    } else if crate::INTERNAL_FOLDERS.contains(&top.as_ref()) {
        Some("Internal file (read-only).")
    } else if std::str::from_utf8(&bytes).is_err() {
        Some("Invalid UTF-8 (read-only). Open in an external editor.")
    } else {
        None
    };
    let safe = safe.into_owned();
    Ok(FilePreview {
        hash: read_only_reason.is_none().then(|| hash::sha256_hex(&bytes)),
        path: shown,
        size,
        modified,
        text: safe,
        truncated,
        binary: false,
        kind: Some(text_meta.map_or(PreviewKind::Text, |meta| meta.kind)),
        mime: text_meta.map(|meta| meta.mime),
        read_only_reason,
    })
}

/// Reads a project file or a tool log for the built-in viewer. Links resolve before the check,
/// so none leads outside the project; pipes and devices are refused.
pub fn preview_file(cwd: PathBuf, path: String) -> BoxFuture<'static, Result<FilePreview>> {
    crate::on_disk(move || read_preview(&cwd, &path))
}
