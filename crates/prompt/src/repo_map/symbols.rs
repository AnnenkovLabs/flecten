//! The names a file declares, remembered until the file changes.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::SystemTime;

use fl_ports::CodeSymbols;

const MAX_FILE_BYTES: u64 = 128 * 1024;
const MAX_SYMBOLS_PER_FILE: usize = 8;
const MAX_CACHED_FILES: usize = 512;

type Seen = (u64, Option<SystemTime>, Vec<String>);

static CACHE: LazyLock<Mutex<HashMap<PathBuf, Seen>>> = LazyLock::new(Mutex::default);

/// Exported names, or all of them when nothing is exported; methods are left out.
pub(super) fn top(symbols: &dyn CodeSymbols, path: &Path) -> Vec<String> {
    let Ok(info) = std::fs::metadata(path) else {
        return Vec::new();
    };
    if info.len() > MAX_FILE_BYTES {
        return Vec::new();
    }
    let stamp = (info.len(), info.modified().ok());
    let cache = || CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((size, modified, names)) = cache().get(path)
        && (*size, *modified) == stamp
    {
        return names.clone();
    }
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let found = symbols.file_symbols(path, &fl_base::strings::lossy(bytes));
    let exported = found.iter().any(|symbol| symbol.exported);
    let mut known = HashSet::new();
    let names: Vec<String> = found
        .iter()
        .filter(|symbol| (!exported || symbol.exported) && !symbol.method)
        .filter(|symbol| known.insert(symbol.name.as_str()))
        .take(MAX_SYMBOLS_PER_FILE)
        .map(|symbol| symbol.name.clone())
        .collect();
    let mut cache = cache();
    if cache.len() >= MAX_CACHED_FILES {
        cache.clear();
    }
    cache.insert(path.to_owned(), (stamp.0, stamp.1, names.clone()));
    names
}
