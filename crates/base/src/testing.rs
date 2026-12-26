//! Help for tests.

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// A folder that is removed when it is dropped.
pub struct TempDir(PathBuf);

/// A new empty folder in the target folder of the build, with its real path.
pub fn temp_dir() -> TempDir {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    // The name stays short: the path of a Unix socket has room for about a hundred bytes.
    let name = format!(
        "{:x}-{:x}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    );
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp")
        .join(name);
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).expect("a folder for the test");
    TempDir(crate::paths::canonical_existing_path(&path).expect("the folder exists"))
}

/// What Windows needs in the environment of every process: without `SystemRoot` it has no network.
/// Empty on other systems.
pub fn windows_variables() -> impl Iterator<Item = (&'static str, std::ffi::OsString)> {
    [
        "SystemRoot",
        "SystemDrive",
        "ComSpec",
        "PATHEXT",
        "TEMP",
        "TMP",
    ]
    .into_iter()
    .filter(|_| cfg!(windows))
    .filter_map(|name| Some((name, std::env::var_os(name)?)))
}

/// A path written as `/a/b`, absolute on every system: `C:\a\b` on Windows.
pub fn absolute(path: &str) -> String {
    if cfg!(windows) {
        format!("C:{}", path.replace('/', "\\"))
    } else {
        path.to_owned()
    }
}

impl Deref for TempDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TempDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
