//! What a project is opened with.

use std::path::PathBuf;
use std::sync::Arc;

use fl_browser::OnBrowserEvent;
use fl_ports::ModelProvider;
use serde_json::Value;

/// Gets the id and the name of a line, its text for the person, and whether it asks for an approval.
pub type LinePush = Arc<dyn Fn(&str, &str, &str, bool) + Send + Sync>;

/// Where the state and the notices of Lines go.
#[derive(Clone)]
pub struct LinesOutput {
    /// Gets the whole state after a change.
    pub changed: Arc<dyn Fn(Value) + Send + Sync>,
    pub push: LinePush,
}

/// The folder to open and who hears of changes.
#[derive(Clone)]
pub struct AppOptions {
    pub cwd: PathBuf,
    /// `None` for chats without a project: `cwd` then only holds their state.
    pub project_root: Option<PathBuf>,
    /// Called when accounts or models changed on their own.
    pub on_refresh: Arc<dyn Fn() + Send + Sync>,
    pub lines: LinesOutput,
    /// Hears of every change and picture of the agent browser.
    pub on_browser: OnBrowserEvent,
    /// Answers in place of every provider of the settings.
    pub provider: Option<Arc<dyn ModelProvider>>,
}

impl AppOptions {
    /// Opens the project in `cwd` with nobody listening.
    pub fn new(cwd: PathBuf) -> Self {
        Self {
            project_root: Some(cwd.clone()),
            cwd,
            on_refresh: Arc::new(|| {}),
            lines: LinesOutput {
                changed: Arc::new(|_| {}),
                push: Arc::new(|_, _, _, _| {}),
            },
            on_browser: Arc::new(|_| {}),
            provider: None,
        }
    }
}
