//! Where the two browsers come from.

use std::path::PathBuf;

use fl_base::{Abort, BoxFuture, Result};
use fl_browser_extensions::{Installer, OnProgress};

/// Finds the program of a browser, and downloads it when the machine has none.
pub trait Programs: Send + Sync {
    fn camoufox(&self, signal: &Abort, progress: OnProgress)
    -> BoxFuture<'static, Result<PathBuf>>;
    fn chrome(&self, signal: &Abort, progress: OnProgress) -> BoxFuture<'static, Result<PathBuf>>;
}

impl Programs for Installer {
    fn camoufox(
        &self,
        signal: &Abort,
        progress: OnProgress,
    ) -> BoxFuture<'static, Result<PathBuf>> {
        Installer::camoufox(self, signal, progress)
    }

    fn chrome(&self, signal: &Abort, progress: OnProgress) -> BoxFuture<'static, Result<PathBuf>> {
        Installer::chrome(self, signal, progress)
    }
}
