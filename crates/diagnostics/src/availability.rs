//! Whether any language server of this machine fits the files of a workspace.

use std::collections::{HashSet, VecDeque};
use std::path::Path;
use std::time::{Duration, Instant};

const MAX_SCAN_ENTRIES: usize = 600;
const MAX_SCAN_TIME: Duration = Duration::from_millis(40);
const MAX_SCAN_DEPTH: usize = 3;
const SKIP_DIRS: [&str; 12] = [
    ".git",
    "node_modules",
    "dist",
    "build",
    ".flecten",
    "target",
    "vendor",
    ".venv",
    "__pycache__",
    ".next",
    ".turbo",
    "coverage",
];
const PRIORITY_DIRS: [&str; 8] = [
    "src", "lib", "app", "pkg", "cmd", "packages", "tests", "test",
];

/// Files that name a project, wherever in the workspace they are.
const MANIFESTS: [&str; 4] = ["tsconfig.json", "jsconfig.json", "go.mod", "Cargo.toml"];

/// Extensions of the files near the top of the workspace and the manifests there, within a small
/// budget.
fn workspace_extensions(cwd: &Path) -> (HashSet<String>, HashSet<&'static str>) {
    let mut extensions = HashSet::new();
    let mut manifests: HashSet<&'static str> = HashSet::new();
    // Those of the top folder count even when the budget runs out before they are met.
    manifests.extend(MANIFESTS.iter().filter(|name| cwd.join(name).exists()));
    let started = Instant::now();
    let mut queue = VecDeque::from([(cwd.to_path_buf(), 0)]);
    let mut visited = 0;
    while visited < MAX_SCAN_ENTRIES && started.elapsed() < MAX_SCAN_TIME {
        let Some((dir, depth)) = queue.pop_front() else {
            break;
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let (mut first, mut rest) = (Vec::new(), Vec::new());
        for entry in entries.flatten() {
            visited += 1;
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if kind.is_dir() {
                if depth < MAX_SCAN_DEPTH && !SKIP_DIRS.contains(&name.as_ref()) {
                    if depth == 0 && PRIORITY_DIRS.contains(&name.as_ref()) {
                        first.push((entry.path(), depth + 1));
                    } else {
                        rest.push((entry.path(), depth + 1));
                    }
                }
            } else if kind.is_file() {
                manifests.extend(MANIFESTS.iter().find(|manifest| **manifest == name));
                let extension = crate::extension(&entry.path());
                if !extension.is_empty() {
                    extensions.insert(extension);
                }
            }
            if visited >= MAX_SCAN_ENTRIES {
                break;
            }
        }
        queue.extend(first);
        queue.extend(rest);
    }
    (extensions, manifests)
}

/// Whether a server binary, or a local `tsserver`, exists for a language found in `cwd`.
pub fn has_available_language_server(cwd: &Path) -> bool {
    available(cwd, &|name| fl_base::env::which(name).is_some())
}

fn available(cwd: &Path, which: &dyn Fn(&str) -> bool) -> bool {
    let (found, manifests) = workspace_extensions(cwd);
    let any = |targets: &[&str]| targets.iter().any(|target| found.contains(*target));
    let exists = |name: &str| manifests.contains(name) || cwd.join(name).exists();
    let tsserver = || {
        (exists("tsconfig.json") || exists("jsconfig.json"))
            && ((exists("node_modules/typescript/lib/tsserver.js")
                && (which("node") || which("bun")))
                || which("tsserver"))
    };
    (any(&crate::JS_TS_EXTENSIONS) && (tsserver() || which("typescript-language-server")))
        || (any(&["py"]) && (which("basedpyright-langserver") || which("pyright-langserver")))
        || (any(&["go"]) && exists("go.mod") && which("gopls"))
        || (any(&["rs"]) && exists("Cargo.toml") && which("rust-analyzer"))
        || (any(&["c", "h", "cpp", "cc", "cxx", "hpp", "hh", "hxx"]) && which("clangd"))
        || (any(&["svelte"]) && which("svelteserver"))
        || (any(&["zig"]) && which("zls"))
        || (any(&["rb"]) && which("solargraph"))
        || (any(&["php"]) && which("intelephense"))
}

#[cfg(test)]
mod tests {
    use super::available;

    #[test]
    fn needs_a_server_for_a_language_that_is_there() {
        let dir = fl_base::testing::temp_dir();
        let cwd: &std::path::Path = &dir;
        std::fs::create_dir_all(cwd.join("src")).unwrap();
        std::fs::write(cwd.join("src/a.ts"), "").unwrap();
        std::fs::write(cwd.join("main.go"), "").unwrap();
        assert!(!available(cwd, &|_| false));
        assert!(available(cwd, &|name| name == "typescript-language-server"));
        assert!(!available(cwd, &|name| name == "gopls"));
        assert!(!available(cwd, &|name| name == "tsserver"));
        std::fs::write(cwd.join("tsconfig.json"), "{}").unwrap();
        assert!(available(cwd, &|name| name == "tsserver"));
        std::fs::write(cwd.join("go.mod"), "").unwrap();
        assert!(available(cwd, &|name| name == "gopls"));
        // A project in a subfolder has its server too.
        std::fs::write(cwd.join("src/lib.rs"), "").unwrap();
        assert!(!available(cwd, &|name| name == "rust-analyzer"));
        std::fs::write(cwd.join("src/Cargo.toml"), "").unwrap();
        assert!(available(cwd, &|name| name == "rust-analyzer"));
    }

    #[test]
    fn a_server_of_the_project_and_header_files_count() {
        let has = |files: &[&str], server: &str| {
            let dir = fl_base::testing::temp_dir();
            for file in files {
                let path = dir.join(file);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, "").unwrap();
            }
            available(&dir, &|name| name == server)
        };
        assert!(!has(&["README.md"], "gopls"));
        assert!(has(&["src/app.py"], "pyright-langserver"));
        assert!(has(&["header.hh"], "clangd"));
        let typescript = [
            "index.ts",
            "tsconfig.json",
            "node_modules/typescript/lib/tsserver.js",
        ];
        assert!(has(&typescript, "bun") && !has(&typescript[..2], "bun"));
        assert!(!super::has_available_language_server(
            &fl_base::testing::temp_dir()
        ));
    }
}
