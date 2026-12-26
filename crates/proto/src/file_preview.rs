//! Which files get a rich preview, and the SQLite viewer's wire types.

use serde::{Deserialize, Serialize};

use crate::check::{number, opt_number};
use crate::str_enum;

str_enum!(PreviewKind {
    Text = "text", Image = "image", Svg = "svg", Pdf = "pdf", Video = "video", Audio = "audio",
    Sqlite = "sqlite", Csv = "csv", Binary = "binary",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FileTypeMeta {
    pub kind: PreviewKind,
    pub mime: &'static str,
}

/// Lowercase extension without the dot, empty when there is none.
pub fn file_extension(path: &str) -> String {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_lowercase();
    match name.rfind('.') {
        Some(dot) if dot > 0 => name[dot + 1..].to_owned(),
        _ => String::new(),
    }
}

/// The preview kind and MIME type of a known extension.
pub fn file_type_from_path(path: &str) -> Option<FileTypeMeta> {
    use PreviewKind::{Audio, Csv, Image, Pdf, Sqlite, Svg, Video};
    let (kind, mime) = match file_extension(path).as_str() {
        "png" => (Image, "image/png"),
        "jpg" | "jpeg" => (Image, "image/jpeg"),
        "gif" => (Image, "image/gif"),
        "webp" => (Image, "image/webp"),
        "avif" => (Image, "image/avif"),
        "bmp" => (Image, "image/bmp"),
        "ico" => (Image, "image/x-icon"),
        "svg" => (Svg, "image/svg+xml"),
        "pdf" => (Pdf, "application/pdf"),
        "mp4" | "m4v" => (Video, "video/mp4"),
        "webm" => (Video, "video/webm"),
        "mov" => (Video, "video/quicktime"),
        "ogv" => (Video, "video/ogg"),
        "mkv" => (Video, "video/x-matroska"),
        "mp3" => (Audio, "audio/mpeg"),
        "wav" => (Audio, "audio/wav"),
        "ogg" => (Audio, "audio/ogg"),
        "flac" => (Audio, "audio/flac"),
        "m4a" => (Audio, "audio/mp4"),
        "aac" => (Audio, "audio/aac"),
        "opus" => (Audio, "audio/opus"),
        "weba" => (Audio, "audio/webm"),
        "sqlite" | "sqlite3" | "db" | "db3" | "s3db" | "sl3" => (Sqlite, "application/x-sqlite3"),
        "csv" => (Csv, "text/csv; charset=utf-8"),
        "tsv" => (Csv, "text/tab-separated-values; charset=utf-8"),
        _ => return None,
    };
    Some(FileTypeMeta { kind, mime })
}

/// Kinds the shell can stream over `flecten-media://`.
pub fn is_streamable_media_kind(kind: PreviewKind) -> bool {
    use PreviewKind::{Audio, Image, Pdf, Svg, Video};
    matches!(kind, Image | Svg | Pdf | Video | Audio)
}

/// "512 B", "1.5 KB", "128 MB".
pub fn format_file_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let units = ["KB", "MB", "GB"];
    let mut value = bytes as f64 / 1024.0;
    let mut index = 0;
    // 1023.5 and up would print as "1024", so it already belongs to the next unit.
    while value >= 1023.5 && index < units.len() - 1 {
        value /= 1024.0;
        index += 1;
    }
    let shown = fl_base::json::to_fixed(value, usize::from(value < 100.0));
    format!("{shown} {}", units[index])
}

/// One SQLite value as the viewer receives it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SqliteCell {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    Text(String),
    Blob {
        #[serde(rename = "type")]
        kind: BlobTag,
        bytes: u64,
        preview: String,
    },
}

str_enum!(BlobTag { Blob = "blob" });
str_enum!(SqliteObjectKind { Table = "table", View = "view", Index = "index", Trigger = "trigger" });
str_enum!(SortDirection { Asc = "asc", Desc = "desc" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SqliteObject {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: SqliteObjectKind,
    pub sql: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_count: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SqliteColumn {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub notnull: bool,
    pub pk: bool,
}

/// Answer of `files.sqlite`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
pub enum SqliteResult {
    #[serde(rename_all = "camelCase")]
    Inspect {
        path: String,
        #[serde(serialize_with = "number")]
        size: f64,
        page_size: u64,
        page_count: u64,
        encoding: String,
        objects: Vec<SqliteObject>,
    },
    #[serde(rename_all = "camelCase")]
    Table {
        path: String,
        table: String,
        columns: Vec<SqliteColumn>,
        rows: Vec<Vec<SqliteCell>>,
        total_rows: u64,
        offset: u64,
        limit: u64,
    },
    #[serde(rename_all = "camelCase")]
    Query {
        path: String,
        columns: Vec<String>,
        rows: Vec<Vec<SqliteCell>>,
        truncated: bool,
        #[serde(serialize_with = "number")]
        duration_ms: f64,
    },
}

/// The `files.sqlite` command, without its `type` and `requestId`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
pub enum FilesSqliteCommand {
    Inspect {
        path: String,
    },
    #[serde(rename_all = "camelCase")]
    Table {
        path: String,
        table: String,
        #[serde(skip_serializing_if = "Option::is_none", serialize_with = "opt_number")]
        limit: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none", serialize_with = "opt_number")]
        offset: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        order_by: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        order_dir: Option<SortDirection>,
        #[serde(skip_serializing_if = "Option::is_none")]
        search: Option<String>,
    },
    Query {
        path: String,
        sql: String,
        #[serde(skip_serializing_if = "Option::is_none", serialize_with = "opt_number")]
        limit: Option<f64>,
    },
}
