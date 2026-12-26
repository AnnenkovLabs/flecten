//! The agent browser of a project. Nothing starts before a chat or the person opens one.

use std::sync::Arc;

use fl_browser::{BrowserOptions, BrowserService};
use fl_browser_vault::{Host, Library};
use fl_ports::browser_folder;

use super::options::AppOptions;

pub(super) fn browser(options: &AppOptions) -> Arc<BrowserService> {
    let folder = browser_folder();
    let vault = Library::new(&folder, Host::current());
    let project = options.project_root.as_ref().unwrap_or(&options.cwd);
    let emit = options.on_browser.clone();
    BrowserService::new(BrowserOptions {
        project: Some(project.to_string_lossy().into_owned()),
        ..BrowserOptions::new(vault, folder, emit)
    })
}
