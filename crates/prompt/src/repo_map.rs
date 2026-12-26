//! A compact map of a repository for the first turn: runtimes, package scripts, the highest ranked
//! source files and their declarations.

mod snapshot;
mod symbols;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fl_base::strings::locale_compare;
use fl_context::{PROFILE_4, estimate_tokens};
use fl_ports::CodeSymbols;

use crate::scan::{Scan, source_files};

pub use snapshot::startup_repo_map;

const RUNTIMES: &[&str] = &["bun", "node", "python3", "pytest", "cargo", "go", "make"];
const PRIORITY_SCRIPTS: &[&str] = &["test", "check", "lint", "build", "typecheck", "dev"];
const ENTRY_STEMS: &[&str] = &["index", "main", "app", "server", "cli", "lib", "mod"];
const SKIP_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "node_modules",
    "dist",
    "build",
    "out",
    "coverage",
    "vendor",
    "target",
    "__pycache__",
    ".venv",
    "venv",
    ".next",
    ".nuxt",
    ".cache",
    ".turbo",
    ".idea",
    ".vscode",
    ".flecten",
    ".flecten-scratch",
    ".agents",
];
const SOURCE_EXTS: &[&str] = &[
    "ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs", "py", "rs", "go", "java", "kt", "rb",
    "php", "c", "h", "cc", "cpp", "hpp", "cs", "swift", "svelte", "vue", "zig",
];

/// Limits of one map.
#[derive(Debug, Clone, Copy)]
pub struct RepoMapOptions {
    pub max_tokens: u64,
    /// Files whose declarations are listed.
    pub max_files: usize,
    /// The prompt never waits longer than this for the map.
    pub budget: Duration,
}

impl Default for RepoMapOptions {
    fn default() -> Self {
        Self {
            max_tokens: 1_500,
            max_files: 24,
            budget: Duration::from_millis(200),
        }
    }
}

fn score(relative: &str) -> i64 {
    let path = relative.to_lowercase();
    let segments: Vec<&str> = path.split('/').collect();
    let name = segments.last().copied().unwrap_or_default();
    let stem = match name.rfind('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    };
    let mut value = 50 - segments.len() as i64 * 4;
    if ["src/", "lib/", "app/", "packages/", "cmd/", "internal/"]
        .iter()
        .any(|root| path.starts_with(root))
    {
        value += 20;
    }
    if ENTRY_STEMS.contains(&stem) {
        value += 15;
    }
    let test = segments
        .iter()
        .any(|part| matches!(*part, "test" | "tests" | "__tests__"))
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.starts_with("test_");
    if test { value - 30 } else { value }
}

fn package_scripts(cwd: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(cwd.join("package.json")) else {
        return Vec::new();
    };
    let Ok(package) = fl_base::json::parse(&text) else {
        return Vec::new();
    };
    let Some(scripts) = package
        .get("scripts")
        .and_then(|scripts| scripts.as_object())
    else {
        return Vec::new();
    };
    let known = |name: &str| scripts.get(name).is_some_and(|script| script.is_string());
    let first = PRIORITY_SCRIPTS.iter().copied().filter(|name| known(name));
    let rest = scripts
        .keys()
        .map(String::as_str)
        .filter(|name| known(name) && !PRIORITY_SCRIPTS.contains(name));
    first.chain(rest).take(8).map(str::to_owned).collect()
}

fn build(cwd: &Path, symbols: Option<&dyn CodeSymbols>, options: RepoMapOptions) -> Option<String> {
    let deadline = Instant::now() + options.budget;
    let mut ranked = source_files(
        cwd,
        &Scan {
            deadline,
            max_entries: 4_000,
            max_depth: 6,
            batch: 16,
            skip: SKIP_DIRS,
            extensions: SOURCE_EXTS,
        },
    );
    if ranked.is_empty() {
        return None;
    }
    let mut lines = vec![
        "## Repository Map\nSnapshot from session start, ranked and truncated. Use glob, grep and read for current details."
            .to_owned(),
    ];
    let runtimes: Vec<&str> = RUNTIMES
        .iter()
        .copied()
        .filter(|name| fl_base::env::which(name).is_some())
        .collect();
    if !runtimes.is_empty() {
        lines[0].push_str(&format!("\nRuntimes: {}", runtimes.join(", ")));
    }
    let scripts = package_scripts(cwd);
    if !scripts.is_empty() {
        lines[0].push_str(&format!("\nPackage scripts: {}", scripts.join(", ")));
    }
    lines[0].push('\n');
    ranked.sort_by(|left, right| {
        score(right)
            .cmp(&score(left))
            .then_with(|| locale_compare(left, right))
    });
    let listed = if Instant::now() < deadline {
        options.max_files
    } else {
        0
    };
    let mut tokens = estimate_tokens(&lines[0], PROFILE_4).tokens;
    for (index, relative) in ranked.iter().enumerate() {
        let names = match symbols {
            Some(symbols) if index < listed => symbols::top(symbols, &cwd.join(relative)),
            _ => Vec::new(),
        };
        let entry = if names.is_empty() {
            format!("- {relative}")
        } else {
            format!("- {relative}: {}", names.join(", "))
        };
        let cost = estimate_tokens(&entry, PROFILE_4).tokens + 1;
        if tokens + cost > options.max_tokens {
            break;
        }
        lines.push(entry);
        tokens += cost;
    }
    Some(lines.join("\n"))
}

/// Builds the map of `cwd` now; `None` when there is no source file.
pub fn build_startup_repo_map(
    cwd: &Path,
    symbols: Option<Arc<dyn CodeSymbols>>,
    options: RepoMapOptions,
) -> fl_base::BoxFuture<'static, Option<String>> {
    let cwd = cwd.to_owned();
    Box::pin(async move {
        fl_base::task::blocking(
            "repository map",
            Box::new(move || Ok(build(&cwd, symbols.as_deref(), options))),
        )
        .await
        .ok()
        .flatten()
    })
}
