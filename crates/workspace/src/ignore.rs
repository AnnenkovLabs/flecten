//! Folders and files that are no source: left out of the file index and of code search.

/// Folders of dependencies, builds, caches and internal state.
pub const IGNORED_DIRECTORIES: [&str; 50] = [
    "node_modules",
    ".git",
    ".hg",
    ".svn",
    "dist",
    "build",
    "out",
    "target",
    "release",
    "coverage",
    ".flecten",
    ".liquid",
    ".flecten-migration",
    ".flecten-scratch",
    ".kilo",
    ".commandcode",
    ".cache",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".svelte-check",
    ".turbo",
    ".vite",
    ".parcel-cache",
    ".output",
    ".vercel",
    ".netlify",
    ".gradle",
    ".mvn",
    ".idea",
    ".vscode-test",
    "__pycache__",
    ".venv",
    "venv",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".tox",
    ".nox",
    ".eggs",
    "vendor",
    "bower_components",
    ".yarn",
    ".pnpm-store",
    "Pods",
    "DerivedData",
    "playwright-report",
    "test-results",
    ".nyc_output",
    "htmlcov",
];

/// Extensions of files that hold no text, in lower case.
pub const BINARY_EXTENSIONS: [&str; 83] = [
    "png", "jpg", "jpeg", "gif", "webp", "avif", "ico", "icns", "bmp", "tif", "tiff", "psd", "ai",
    "eps", "mp3", "wav", "flac", "ogg", "aac", "m4a", "opus", "mp4", "mov", "avi", "mkv", "webm",
    "wmv", "woff", "woff2", "ttf", "otf", "eot", "zip", "tar", "gz", "tgz", "bz2", "xz", "7z",
    "rar", "zst", "br", "dmg", "pkg", "deb", "rpm", "appimage", "msi", "exe", "dll", "so", "dylib",
    "a", "o", "obj", "lib", "pdb", "class", "jar", "war", "ear", "pyc", "pyo", "pyd", "wasm",
    "node", "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "sqlite", "sqlite3", "db",
    "db-wal", "db-shm", "bin", "dat", "pack", "idx", "lockb",
];

/// Lock and system files, in lower case.
pub const SEARCH_IGNORED_FILES: [&str; 13] = [
    "package-lock.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lock",
    "bun.lockb",
    "cargo.lock",
    "poetry.lock",
    "gemfile.lock",
    "composer.lock",
    "go.sum",
    "flake.lock",
    ".ds_store",
    "thumbs.db",
];

fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Whether a part of a `/` separated path is an ignored folder.
pub fn is_ignored_path(path: &str) -> bool {
    path.split('/')
        .any(|part| IGNORED_DIRECTORIES.contains(&part))
}

pub fn is_binary_extension(path: &str) -> bool {
    match base_name(path).rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => {
            BINARY_EXTENSIONS.contains(&extension.to_lowercase().as_str())
        }
        _ => false,
    }
}

/// Binary, lock, source map and minified files.
pub fn is_excluded_from_search(path: &str) -> bool {
    if is_ignored_path(path) || is_binary_extension(path) {
        return true;
    }
    let name = base_name(path).to_lowercase();
    SEARCH_IGNORED_FILES.contains(&name.as_str())
        || [".min.js", ".min.css", ".js.map", ".css.map", ".d.ts.map"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
}
