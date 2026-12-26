//! Which language server checks a file.

use std::ffi::OsString;
use std::path::Path;

/// A language server and the language id it takes for a file.
#[derive(Debug, Clone)]
pub struct LspServerSpec {
    pub id: &'static str,
    pub language_id: &'static str,
    pub command: Vec<OsString>,
}

/// The server for the file, when one is installed; Go and Rust also need their project file.
pub fn resolve_lsp_spec(cwd: &Path, file: &Path) -> Option<LspServerSpec> {
    let extension = crate::extension(file);
    let spec = |id, language_id, programs: &[&str], args: &[&str]| {
        let program = programs.iter().find_map(|name| fl_base::env::which(name))?;
        let mut command = vec![program.into_os_string()];
        command.extend(args.iter().map(OsString::from));
        Some(LspServerSpec {
            id,
            language_id,
            command,
        })
    };
    let typescript = |language| {
        spec(
            "typescript",
            language,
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
            &["basedpyright-langserver", "pyright-langserver"],
            &["--stdio"],
        ),
        "go" if cwd.join("go.mod").exists() => spec("go", "go", &["gopls"], &[]),
        "rs" if cwd.join("Cargo.toml").exists() => spec("rust", "rust", &["rust-analyzer"], &[]),
        "c" => spec("clangd", "c", &["clangd"], &[]),
        "h" | "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => {
            spec("clangd", "cpp", &["clangd"], &[])
        }
        "svelte" => spec("svelte", "svelte", &["svelteserver"], &["--stdio"]),
        "zig" => spec("zig", "zig", &["zls"], &[]),
        "rb" => spec("ruby", "ruby", &["solargraph"], &["stdio"]),
        "php" => spec("php", "php", &["intelephense"], &["--stdio"]),
        _ => None,
    }
}
