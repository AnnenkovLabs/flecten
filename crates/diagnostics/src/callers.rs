//! Where a name is used: the language server's references, else `rg`, else a walk of the folder.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use fl_base::paths::{resolve, resolve_from};
use fl_base::{Abort, utf16};
use fl_ports::FileDiagnostics;
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;

use crate::peer::file_uri;
use crate::ripple::ChangedExportedSignature;

pub(crate) const MAX_CALLERS: usize = 10;
const RG_TIMEOUT: Duration = Duration::from_millis(1500);
const MAX_RG_BYTES: u64 = 4 << 20;
const MAX_SNIPPET: usize = 100;
const MAX_WALK_FILES: usize = 500;
const MAX_WALK_CHARS: usize = 256 * 1024;
const SKIP_DIRS: [&str; 6] = [
    ".git",
    "node_modules",
    "dist",
    "build",
    ".flecten",
    ".agents",
];

pub(crate) struct CallerHit {
    pub file: PathBuf,
    pub line: u64,
    pub symbol: String,
    pub snippet: String,
}

fn whole_identifier(line: &str, name: &str) -> bool {
    let part = |char: char| char.is_ascii_alphanumeric() || char == '_' || char == '$';
    !name.is_empty()
        && line.match_indices(name).any(|(at, _)| {
            !line[..at].ends_with(part) && !line[at + name.len()..].starts_with(part)
        })
}

fn hit(file: PathBuf, line: u64, symbol: &str, text: &str) -> CallerHit {
    let snippet = if utf16::len(text) > MAX_SNIPPET {
        format!("{}...", utf16::slice(text, 0, MAX_SNIPPET))
    } else {
        text.to_owned()
    };
    CallerHit {
        file,
        line,
        symbol: symbol.to_owned(),
        snippet,
    }
}

pub(crate) async fn server_callers(
    file: &Path,
    after: &str,
    change: &ChangedExportedSignature,
    diagnostics: &dyn FileDiagnostics,
    signal: &Abort,
) -> Vec<CallerHit> {
    let line = after.split('\n').nth(change.line - 1).unwrap_or("");
    let column = line
        .find(&change.name)
        .map_or(0, |at| utf16::len(&line[..at]));
    let params = json!({
        "textDocument": {"uri": file_uri(file)},
        "position": {"line": change.line - 1, "character": column},
        "context": {"includeDeclaration": false},
    });
    let Value::Object(params) = params else {
        return Vec::new();
    };
    let answer = diagnostics
        .query_lsp(file, "textDocument/references", params, signal.clone())
        .await;
    let Ok(Value::Array(locations)) = answer else {
        return Vec::new();
    };
    locations
        .iter()
        .filter_map(|location| {
            let uri = url::Url::parse(location["uri"].as_str()?).ok()?;
            let target = resolve(&uri.to_file_path().ok()?);
            let line = location["range"]["start"]["line"]
                .as_u64()
                .map_or(1, |line| line + 1);
            (target != file).then(|| hit(target, line, &change.name, ""))
        })
        .take(MAX_CALLERS)
        .collect()
}

fn walk(cwd: &Path, file: &Path, name: &str, signal: &Abort) -> Vec<CallerHit> {
    let mut hits = Vec::new();
    let mut queue = VecDeque::from([cwd.to_path_buf()]);
    let mut visited = 0;
    while hits.len() < MAX_CALLERS && visited < MAX_WALK_FILES && !signal.is_aborted() {
        let Some(dir) = queue.pop_front() else {
            break;
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if hits.len() >= MAX_CALLERS || signal.is_aborted() {
                break;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                if !SKIP_DIRS.contains(&entry.file_name().to_string_lossy().as_ref()) {
                    queue.push_back(path);
                }
                continue;
            }
            let path = resolve(&path);
            if !kind.is_file() || path == file {
                continue;
            }
            visited += 1;
            // A UTF-16 unit takes at most three bytes.
            if entry
                .metadata()
                .map_or(true, |info| info.len() > 3 * MAX_WALK_CHARS as u64)
            {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            if utf16::len(&text) > MAX_WALK_CHARS || text.contains('\0') || !text.contains(name) {
                continue;
            }
            for (index, line) in text.split('\n').enumerate() {
                if hits.len() >= MAX_CALLERS {
                    break;
                }
                let line = line.trim();
                if whole_identifier(line, name) {
                    hits.push(hit(path.clone(), index as u64 + 1, name, line));
                }
            }
        }
    }
    hits
}

/// The hits among the `path:line:text` lines of `rg`.
fn parse_matches(output: &str, cwd: &Path, file: &Path, name: &str) -> Vec<CallerHit> {
    output
        .split('\n')
        .filter_map(|line| {
            let (path, rest) = line.split_once(':')?;
            let (number, text) = rest.split_once(':')?;
            let path = resolve_from(cwd, Path::new(path));
            let number = number.parse::<u64>().ok().filter(|number| *number > 0)?;
            let text = text.trim();
            (path != file && whole_identifier(text, name)).then(|| hit(path, number, name, text))
        })
        .take(MAX_CALLERS)
        .collect()
}

pub(crate) async fn search_callers(
    cwd: &Path,
    file: &Path,
    name: &str,
    signal: &Abort,
) -> Vec<CallerHit> {
    if signal.is_aborted() {
        return Vec::new();
    }
    let Some(rg) = fl_base::env::which("rg") else {
        let (cwd, file) = (cwd.to_owned(), file.to_owned());
        let (name, signal) = (name.to_owned(), signal.clone());
        let work = move || Ok(walk(&cwd, &file, &name, &signal));
        return fl_base::task::blocking("caller-walk", Box::new(work))
            .await
            .unwrap_or_default();
    };
    let flags = [
        "--fixed-strings",
        "--line-number",
        "--no-heading",
        "--max-count",
        "20",
        "--glob",
        "!.git",
        "--glob",
        "!node_modules",
        "--glob",
        "!dist",
        "--glob",
        "!build",
        "--",
    ];
    let mut command = tokio::process::Command::new(rg);
    command
        .args(flags.map(OsStr::new))
        .args([name, "."])
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let Ok(mut child) = command.spawn() else {
        return Vec::new();
    };
    let Some(stdout) = child.stdout.take() else {
        return Vec::new();
    };
    // What arrived before the time was up still counts.
    let mut output = Vec::new();
    let mut limited = stdout.take(MAX_RG_BYTES);
    tokio::select! {
        _ = tokio::time::timeout(RG_TIMEOUT, limited.read_to_end(&mut output)) => {}
        _ = signal.cancelled() => {}
    }
    let _ = child.start_kill();
    parse_matches(&String::from_utf8_lossy(&output), cwd, file, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_whole_names_outside_the_changed_file() {
        let output = "./lib.py:1:def total():\n./app.py:2:print(total(1))\n./b.py:3:totals = 1\n";
        let cwd = Path::new("/w");
        let hits = parse_matches(output, cwd, Path::new("/w/lib.py"), "total");
        assert_eq!(hits.len(), 1);
        assert_eq!(
            (hits[0].file.as_path(), hits[0].line),
            (Path::new("/w/app.py"), 2)
        );
    }

    #[test]
    fn walks_the_folder_without_rg() {
        let dir = fl_base::testing::temp_dir();
        let cwd = resolve(&dir);
        std::fs::write(cwd.join("lib.py"), "def total(): pass\n").unwrap();
        std::fs::write(cwd.join("app.py"), "x = 1\n  total()\n").unwrap();
        std::fs::create_dir(cwd.join("dist")).unwrap();
        std::fs::write(cwd.join("dist/out.py"), "total()\n").unwrap();
        let hits = walk(&cwd, &cwd.join("lib.py"), "total", &Abort::new());
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].line, hits[0].snippet.as_str()), (2, "total()"));
    }
}
