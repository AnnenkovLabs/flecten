//! A local look before the first turn: toolchains, check commands and the files the task names, so a
//! simple task can edit on the first turn.

mod commands;
mod files;
mod signals;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use fl_base::BoxFuture;
use fl_context::{PROFILE_4, estimate_tokens};
use fl_ports::ReadTracker;

const MAX_PRELOAD_FILE_BYTES: u64 = 12 * 1024;
const MAX_PREVIEW_LINES: usize = 90;
const TOOLCHAINS: &[&str] = &[
    "bun", "node", "python3", "pytest", "cargo", "go", "gcc", "make",
];

/// Limits of a preflight and what it may read.
#[derive(Clone)]
pub struct PreflightOptions {
    pub budget: Duration,
    pub max_tokens: u64,
    pub max_files: usize,
    /// Whether the rules let the model read a file without asking; asked with the resolved path.
    pub readable: Arc<dyn Fn(&Path) -> bool + Send + Sync>,
}

impl PreflightOptions {
    /// The usual limits with the read rule of the session.
    pub fn new(readable: Arc<dyn Fn(&Path) -> bool + Send + Sync>) -> Self {
        Self {
            budget: Duration::from_millis(150),
            max_tokens: 1_200,
            max_files: 3,
            readable,
        }
    }
}

/// What the model gets before its first turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreflightBundle {
    pub text: String,
    pub detected_check_command: Option<String>,
    pub preloaded_files: Vec<String>,
}

/// Collects the bundle; files shown whole are recorded in `reads`.
pub fn build_zero_step_preflight(
    cwd: &Path,
    prompt: &str,
    reads: Arc<dyn ReadTracker>,
    options: PreflightOptions,
) -> BoxFuture<'static, Option<PreflightBundle>> {
    let (cwd, prompt) = (cwd.to_owned(), prompt.to_owned());
    Box::pin(async move {
        fl_base::task::blocking(
            "preflight",
            Box::new(move || Ok(build(&cwd, &prompt, reads.as_ref(), &options))),
        )
        .await
        .ok()
        .flatten()
    })
}

fn build(
    cwd: &Path,
    prompt: &str,
    reads: &dyn ReadTracker,
    options: &PreflightOptions,
) -> Option<PreflightBundle> {
    let deadline = Instant::now() + options.budget;
    let signals = signals::extract(prompt);
    let detected = commands::detect(cwd);
    let ordered = files::candidates(cwd, &signals, options.max_files, deadline);

    let mut lines = vec!["## Zero-Step Preflight".to_owned()];
    let toolchains: Vec<&str> = TOOLCHAINS
        .iter()
        .copied()
        .filter(|name| fl_base::env::which(name).is_some())
        .collect();
    if !toolchains.is_empty() {
        lines.push(format!("Toolchains: {}", toolchains.join(", ")));
    }
    if !detected.commands.is_empty() {
        lines.push(format!("Commands: {}", detected.commands.join(" | ")));
    }

    let mut preloaded = Vec::new();
    let mut used = estimate_tokens(&lines.join("\n"), PROFILE_4).tokens;
    let root: Option<PathBuf> = fl_base::paths::real_path(cwd).ok();
    for relative in ordered.iter().take(options.max_files) {
        if Instant::now() >= deadline {
            break;
        }
        let path = cwd.join(relative);
        // A link must not carry a file from outside the workspace into the context.
        let Ok(real) = fl_base::paths::real_path(&path) else {
            continue;
        };
        let inside = root.as_ref().is_some_and(|root| real.starts_with(root));
        if !inside || !(options.readable)(&real) {
            continue;
        }
        let small = std::fs::metadata(&real)
            .is_ok_and(|info| info.is_file() && (1..=MAX_PRELOAD_FILE_BYTES).contains(&info.len()));
        if !small {
            continue;
        }
        let Ok(bytes) = std::fs::read(&real) else {
            continue;
        };
        let content = fl_base::strings::lossy(bytes);
        if content.contains('\0') {
            continue;
        }
        let total = content.split('\n').count();
        let preview: Vec<String> = content
            .split('\n')
            .take(MAX_PREVIEW_LINES)
            .enumerate()
            .map(|(index, line)| format!("{}: {line}", index + 1))
            .collect();
        let hidden = total.saturating_sub(MAX_PREVIEW_LINES);
        let note = if hidden > 0 {
            format!("\n[{hidden} more lines]")
        } else {
            String::new()
        };
        let block = format!("\n### Preloaded: {relative}\n{}{note}", preview.join("\n"));
        let cost = estimate_tokens(&block, PROFILE_4).tokens;
        if used + cost > options.max_tokens {
            continue;
        }
        // A cut preview is not a read: the file must still be read before it is overwritten.
        if hidden == 0 {
            reads.record(&path.to_string_lossy(), &content);
        }
        preloaded.push(relative.clone());
        lines.push(block);
        used += cost;
    }

    (lines.len() > 1).then(|| PreflightBundle {
        text: lines.join("\n"),
        detected_check_command: detected.primary,
        preloaded_files: preloaded,
    })
}
