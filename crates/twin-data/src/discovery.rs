//! Discovery visits metadata only. Bodies are opened only by an explicit training action.

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use fl_base::strings::locale_compare;
use fl_base::{Abort, BoxFuture, Error, Result, task, utf16};
use fl_proto_services::twin::{TwinSource, TwinSourceId, TwinSourceStatus};

use crate::sources::{ENTRY_LIMIT, SourceDiscovery};
use crate::sqlite::scan_database;
use crate::taste::collect_command_code_taste;
use crate::walk::Walk;

const UNKNOWN_DATABASE: &str = "Native databases outside the documented adapter schema were not read. JSON exports can be imported where supported.";
const CURSOR_NOTE: &str = "Only messages.json and conversation.json exports with explicit user roles are supported. Cursor native blob databases are not decoded.";

fn kilo_roots(home: &Path) -> Vec<PathBuf> {
    [
        ".local/share/kilo",
        ".local/share/kilo-desktop-light/data/kilo",
        ".kilocode/tasks",
        ".config/Code/User/globalStorage/kilocode.kilo-code/tasks",
        ".config/Cursor/User/globalStorage/kilocode.kilo-code/tasks",
        ".config/Antigravity IDE/User/globalStorage/kilocode.kilo-code/tasks",
    ]
    .iter()
    .map(|path| home.join(path))
    .collect()
}

/// What tells two paths of one database apart.
#[cfg(unix)]
fn identity(path: &Path, info: &fs::Metadata) -> impl std::hash::Hash + Eq + use<> {
    use std::os::unix::fs::MetadataExt;
    let _ = path;
    (info.dev(), info.ino())
}

#[cfg(not(unix))]
fn identity(path: &Path, _info: &fs::Metadata) -> impl std::hash::Hash + Eq + use<> {
    fl_base::paths::real_path(path).unwrap_or_else(|_| path.to_owned())
}

fn sort(found: &mut SourceDiscovery) {
    found.files.sort_by(|a, b| {
        b.modified
            .total_cmp(&a.modified)
            .then_with(|| locale_compare(&a.path.to_string_lossy(), &b.path.to_string_lossy()))
    });
}

fn database(found: &mut SourceDiscovery, path: PathBuf, sessions: u64) {
    found.source.available = true;
    found.source.sessions = sessions;
    found.source.status = TwinSourceStatus::Ready;
    found.source.warnings.clear();
    found.databases = vec![path];
}

fn kilo(found: &mut SourceDiscovery, abort: &Abort) -> Result<()> {
    let roots: Vec<PathBuf> = kilo_roots(&found.home)
        .into_iter()
        .filter(|root| fs::symlink_metadata(root).is_ok_and(|info| info.is_dir()))
        .collect();
    found.source.warnings.clear();
    let Some(first) = roots.first() else {
        found.source.available = false;
        found.source.status = TwinSourceStatus::Missing;
        return Ok(());
    };
    let mut walk = Walk::new(TwinSourceId::Kilo, abort);
    let mut sessions = 0;
    let mut seen = HashSet::new();
    for root in &roots {
        let path = root.join("kilo.db");
        if let Ok(info) = fs::symlink_metadata(&path)
            && seen.insert(identity(&path, &info))
            && let Ok(Some(count)) = scan_database(TwinSourceId::Kilo, &path)
        {
            sessions += count;
            found.databases.push(path);
        }
        walk.visit(root)?;
    }
    found.files = walk.files;
    sort(found);
    let total = sessions + found.files.len() as u64;
    let shown = found.databases.first().unwrap_or(first);
    found.source.path = shown.to_string_lossy().into_owned();
    found.source.available = true;
    found.source.sessions = total;
    found.source.status = if total > 0 {
        TwinSourceStatus::Ready
    } else {
        TwinSourceStatus::Unsupported
    };
    found.source.warnings = walk.warnings;
    Ok(())
}

fn scan(found: &mut SourceDiscovery, abort: &Abort) -> Result<()> {
    let id = found.source.id;
    let root = PathBuf::from(&found.source.path);
    if id == TwinSourceId::Hermes {
        let path = root.parent().unwrap_or(&root).join("state.db");
        if let Some(count) = scan_database(id, &path)? {
            found.source.path = path.to_string_lossy().into_owned();
            database(found, path, count);
            return Ok(());
        }
    }
    if id == TwinSourceId::Kilo {
        return kilo(found, abort);
    }
    let info = fs::symlink_metadata(&root).map_err(|error| Error::file("read", &root, error))?;
    if !info.is_dir() {
        return Err(Error::invalid(
            "Source must be a regular directory, not a symbolic link",
        ));
    }
    if id == TwinSourceId::Opencode {
        let path = root.join("opencode.db");
        match scan_database(id, &path)? {
            Some(count) => database(found, path, count),
            None => {
                found.source.available = true;
                found.source.status = TwinSourceStatus::Unsupported;
                found.source.warnings = vec![
                    "This OpenCode store is not a supported message/part SQLite schema.".to_owned(),
                ];
            }
        }
        return Ok(());
    }
    let mut walk = Walk::new(id, abort);
    walk.visit(&root)?;
    let limited = walk.entries >= ENTRY_LIMIT;
    let mut warnings = walk.warnings;
    if limited {
        warnings.push("Discovery stopped at 20,000 filesystem entries.".to_owned());
    }
    if walk.unknown {
        warnings.push(UNKNOWN_DATABASE.to_owned());
    }
    if id == TwinSourceId::Cursor {
        warnings.push(CURSOR_NOTE.to_owned());
    }
    if id == TwinSourceId::Commandcode
        && let Ok((entries, files @ 1..)) =
            collect_command_code_taste(&found.cwd, &found.home, &[], abort)
    {
        warnings.push(format!(
            "Found {files} Taste file(s) with {} entries across global and project categories.",
            entries.len()
        ));
    }
    found.files = walk.files;
    sort(found);
    found.source.available = true;
    found.source.sessions = found.files.len() as u64;
    found.source.status = match () {
        () if limited => TwinSourceStatus::Limited,
        () if found.files.is_empty() => TwinSourceStatus::Unsupported,
        () => TwinSourceStatus::Ready,
    };
    found.source.warnings = warnings;
    Ok(())
}

/// A source that could not be scanned, unless Command Code still has Taste files.
fn failure(found: &mut SourceDiscovery, error: &Error, abort: &Abort) {
    found.files.clear();
    found.databases.clear();
    if found.source.id == TwinSourceId::Commandcode
        && let Ok((entries, files @ 1..)) =
            collect_command_code_taste(&found.cwd, &found.home, &[], abort)
    {
        found.source.available = true;
        found.source.sessions = files as u64;
        found.source.status = TwinSourceStatus::Ready;
        found.source.warnings = vec![format!(
            "Found {files} Taste file(s) with {} entries.",
            entries.len()
        )];
        return;
    }
    let missing = error
        .io_error()
        .is_some_and(|io| io.kind() == ErrorKind::NotFound);
    found.source.available = !missing;
    found.source.status = if missing {
        TwinSourceStatus::Missing
    } else {
        TwinSourceStatus::Error
    };
    found.source.warnings = if missing {
        Vec::new()
    } else {
        vec![utf16::head(&error.to_string(), 1000).to_owned()]
    };
}

/// Looks for the sessions of one source. What goes wrong is part of the answer.
pub fn discover_source(
    source: TwinSource,
    cwd: PathBuf,
    home: PathBuf,
    abort: Abort,
) -> BoxFuture<'static, Result<SourceDiscovery>> {
    task::blocking(
        "scan twin source",
        Box::new(move || {
            let mut found = SourceDiscovery {
                source,
                files: Vec::new(),
                databases: Vec::new(),
                cwd,
                home,
            };
            if let Err(error) = scan(&mut found, &abort) {
                failure(&mut found, &error, &abort);
            }
            Ok(found)
        }),
    )
}
