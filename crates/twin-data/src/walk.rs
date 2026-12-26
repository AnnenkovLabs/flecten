//! Which files of a source are sessions of the person. Only names and metadata are read, plus the
//! header that marks a session of a subagent.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::UNIX_EPOCH;

use fl_base::fs::open_regular;
use fl_base::{Abort, Error, Result, strings, utf16};
use fl_proto_services::twin::TwinSourceId;

use crate::files::{file_name, has_extension};
use crate::formats::is_auxiliary;
use crate::sources::{ENTRY_LIMIT, FILE_LIMIT, SourceFile, session_key};

fn session_file(id: TwinSourceId, file: &Path, relative: &Path) -> bool {
    use TwinSourceId::*;
    let name = file_name(file);
    let parts: Vec<_> = relative.iter().collect();
    let skipped = [
        "subagents",
        "subagent",
        "memory",
        "pages",
        "checkpoints",
        "tmp",
        "cache",
    ];
    if parts.iter().any(|part| skipped.iter().any(|s| part == s))
        || name.starts_with("subagent")
        || name.starts_with("request_dump_")
        || name.ends_with(".checkpoints.jsonl")
    {
        return false;
    }
    let jsonl = has_extension(file, &["jsonl"]);
    let packed = name.ends_with(".jsonl.zst");
    match id {
        Flecten => {
            let parent = file.parent().map(file_name).unwrap_or_default();
            let worker = parent.ends_with("_worker")
                || parent.contains("_sub_")
                || parent.starts_with("sub_");
            !worker && name == "events.jsonl"
        }
        Omp | Commandcode => parts.len() <= 2 && jsonl,
        Kilo => name == "api_conversation_history.json",
        Opencode => false,
        Cursor => name == "messages.json" || name == "conversation.json",
        Hermes => jsonl || name == "messages.json",
        Deepseek => {
            packed || name.ends_with(".jsonl.zstd") || has_extension(file, &["jsonl", "json"])
        }
        Codex => packed || jsonl,
        Claude => jsonl,
    }
}

/// Whether the first lines name a session of a subagent. A file that cannot be read here is left
/// to the import, which reports it.
fn auxiliary_header(id: TwinSourceId, path: &Path) -> bool {
    use TwinSourceId::*;
    if !matches!(id, Codex | Omp | Claude | Commandcode) || has_extension(path, &["zst", "zstd"]) {
        return false;
    }
    let mut head = Vec::new();
    let read =
        open_regular(path).is_ok_and(|file| file.take(16_384).read_to_end(&mut head).is_ok());
    read && strings::lossy(head)
        .split('\n')
        .take(5)
        .filter_map(|line| fl_base::json::from_str(line).ok())
        .any(|record| is_auxiliary(id, &record))
}

/// What the walk of one source found so far.
pub(crate) struct Walk<'a> {
    pub source: TwinSourceId,
    pub abort: &'a Abort,
    pub files: Vec<SourceFile>,
    pub warnings: Vec<String>,
    /// Visited filesystem entries, shared by every folder of the source.
    pub entries: usize,
    /// A database of an unknown kind was passed over.
    pub unknown: bool,
}

impl<'a> Walk<'a> {
    pub fn new(source: TwinSourceId, abort: &'a Abort) -> Self {
        Self {
            source,
            abort,
            files: Vec::new(),
            warnings: Vec::new(),
            entries: 0,
            unknown: false,
        }
    }

    pub fn visit(&mut self, root: &Path) -> Result<()> {
        let entries = fs::read_dir(root).map_err(|error| Error::file("read", root, error))?;
        self.folder(root, entries, 0)
    }

    fn warn(&mut self, what: &str, root: &Path, path: &Path) {
        let relative = path.strip_prefix(root).unwrap_or(path).to_string_lossy();
        let text = format!("{what}: {relative}");
        self.warnings.push(utf16::head(&text, 1000).to_owned());
    }

    fn folder(&mut self, root: &Path, entries: fs::ReadDir, depth: usize) -> Result<()> {
        use TwinSourceId::*;
        for entry in entries {
            self.abort.check()?;
            self.entries += 1;
            if self.entries > ENTRY_LIMIT {
                break;
            }
            let Ok((entry, kind)) = entry.and_then(|e| e.file_type().map(|kind| (e, kind))) else {
                continue;
            };
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if kind.is_dir() {
                let skipped = ["subagents", "subagent", "memory", "pages"].contains(&name.as_str())
                    || self.source == Flecten
                        && (name.ends_with("_worker") || name.contains("_sub_"))
                    || matches!(self.source, Omp | Commandcode) && depth >= 1;
                if skipped || depth >= 7 || self.entries >= ENTRY_LIMIT {
                    continue;
                }
                match fs::read_dir(&path) {
                    Ok(inner) => self.folder(root, inner, depth + 1)?,
                    Err(_) => self.warn("Skipped unreadable folder", root, &path),
                }
            } else if kind.is_file() {
                let relative = path.strip_prefix(root).unwrap_or(&path);
                if session_file(self.source, &path, relative) {
                    self.add(root, &path, relative);
                } else if has_extension(&path, &["db", "sqlite"])
                    && !(self.source == Kilo && name == "kilo.db")
                {
                    self.unknown = true;
                }
            }
        }
        Ok(())
    }

    fn add(&mut self, root: &Path, path: &Path, relative: &Path) {
        let Ok(info) = fs::symlink_metadata(path) else {
            return;
        };
        if !info.is_file() || info.len() > FILE_LIMIT {
            return self.warn("Skipped oversized session", root, path);
        }
        if auxiliary_header(self.source, path) {
            return;
        }
        let modified = info
            .modified()
            .ok()
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
            .map_or(0.0, |age| age.as_secs_f64() * 1000.0);
        self.files.push(SourceFile {
            path: path.to_owned(),
            modified,
            session_id: session_key(&relative.to_string_lossy()),
        });
    }
}
