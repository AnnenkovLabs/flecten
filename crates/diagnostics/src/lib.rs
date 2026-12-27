//! Errors in the files a session changes: fast local syntax checks, `tsserver` and language
//! servers, and the notes a writing tool adds to its result.

mod availability;
mod callers;
mod checkers;
mod delta;
mod health;
mod inner;
mod lsp;
mod lsp_items;
mod lsp_spec;
mod peer;
mod post_write;
mod progress;
mod ripple;
mod service;
mod tsserver;
mod tsserver_map;

pub use availability::has_available_language_server;
pub use checkers::run_fast_native_check;
pub use delta::compute_diagnostic_delta;
pub use inner::ServersAllowed;
pub use post_write::{PostWriteChecks, new_syntax_errors};
pub use ripple::{
    ChangedExportedSignature, compute_ripple_checklist, detect_changed_exported_signatures,
};
pub use service::DiagnosticsService;

/// The extension of a path in lower case, without the dot.
pub(crate) fn extension(path: &std::path::Path) -> String {
    path.extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

const JS_TS_EXTENSIONS: [&str; 8] = ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];
