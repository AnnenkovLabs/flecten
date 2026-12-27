//! Which language server checks a file.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// A language server and the language id it takes for a file.
#[derive(Debug, Clone)]
pub struct LspServerSpec {
    pub id: &'static str,
    pub language_id: &'static str,
    pub command: Vec<OsString>,
    /// The Python environment of the project, whose interpreter the server is to use.
    pub environment: Option<PathBuf>,
    /// The folder the server takes for the project.
    pub root: PathBuf,
}

/// Files that make a folder a TypeScript or JavaScript project.
pub(crate) const TS_MANIFESTS: [&str; 2] = ["tsconfig.json", "jsconfig.json"];

/// The folder of the project of `file`: of those from it up to the opened `cwd` that hold one of
/// `manifests`, the outermost, so that the members of a workspace share its server.
pub(crate) fn project_root(cwd: &Path, file: &Path, manifests: &[&str]) -> Option<PathBuf> {
    let holds = |folder: &Path| manifests.iter().any(|name| folder.join(name).exists());
    let above = file.ancestors().skip(1);
    let found = above
        .take_while(|folder| folder.starts_with(cwd))
        .filter(|folder| holds(folder))
        .last();
    // A file outside the opened folder is checked in the project of that folder, as before.
    found
        .or_else(|| Some(cwd).filter(|folder| holds(folder)))
        .map(Path::to_owned)
}

/// The server for the file, when one is installed; Go and Rust also need their project file.
pub fn resolve_lsp_spec(cwd: &Path, file: &Path) -> Option<LspServerSpec> {
    let extension = crate::extension(file);
    let spec = |id, language_id, root: PathBuf, programs: &[&str], args: &[&str]| {
        let program = programs.iter().find_map(|name| fl_base::env::which(name))?;
        let mut command = vec![program.into_os_string()];
        command.extend(args.iter().map(OsString::from));
        Some(LspServerSpec {
            id,
            language_id,
            command,
            environment: (id == "python")
                .then(|| cwd.join(".venv"))
                .filter(|folder| folder.is_dir()),
            root,
        })
    };
    let here = || cwd.to_owned();
    let typescript = |language| {
        spec(
            "typescript",
            language,
            project_root(cwd, file, &TS_MANIFESTS).unwrap_or_else(here),
            &["typescript-language-server"],
            &["--stdio"],
        )
    };
    match extension.as_str() {
        "ts" | "mts" | "cts" => typescript("typescript"),
        "tsx" => typescript("typescriptreact"),
        "js" | "mjs" | "cjs" => typescript("javascript"),
        "jsx" => typescript("javascriptreact"),
        "py" => spec(
            "python",
            "python",
            here(),
            &["basedpyright-langserver", "pyright-langserver"],
            &["--stdio"],
        ),
        "go" => {
            let root = project_root(cwd, file, &["go.mod"])?;
            spec("go", "go", root, &["gopls"], &[])
        }
        "rs" => {
            let root = project_root(cwd, file, &["Cargo.toml"])?;
            spec("rust", "rust", root, &["rust-analyzer"], &[])
        }
        "c" => spec("clangd", "c", here(), &["clangd"], &[]),
        "h" | "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => {
            spec("clangd", "cpp", here(), &["clangd"], &[])
        }
        "svelte" => spec("svelte", "svelte", here(), &["svelteserver"], &["--stdio"]),
        "zig" => spec("zig", "zig", here(), &["zls"], &[]),
        "rb" => spec("ruby", "ruby", here(), &["solargraph"], &["stdio"]),
        "php" => spec("php", "php", here(), &["intelephense"], &["--stdio"]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::project_root;

    #[test]
    fn the_project_of_a_file_is_the_outermost_one_below_the_opened_folder() {
        let dir = fl_base::testing::temp_dir();
        let cwd: &std::path::Path = &dir;
        let file = cwd.join("app/crates/one/src/lib.rs");
        std::fs::create_dir_all(cwd.join("app/crates/one/src")).unwrap();
        assert_eq!(project_root(cwd, &file, &["Cargo.toml"]), None);
        std::fs::write(cwd.join("app/crates/one/Cargo.toml"), "").unwrap();
        let found = project_root(cwd, &file, &["Cargo.toml"]);
        assert_eq!(found, Some(cwd.join("app/crates/one")));
        std::fs::write(cwd.join("app/Cargo.toml"), "").unwrap();
        let found = project_root(cwd, &file, &["Cargo.toml"]);
        assert_eq!(found, Some(cwd.join("app")));
        // Never above the opened folder.
        let below = cwd.join("app/crates");
        let found = project_root(&below, &file, &["Cargo.toml"]);
        assert_eq!(found, Some(below.join("one")));
    }
}
