//! Archived pages of a session: `pages/<n>.md` with the summary that took the place of old
//! conversation, and `pages/<n>.transcript.md` with its full text.

mod archive;
mod files;

use std::path::PathBuf;
use std::sync::Arc;

use fl_base::fs::{create_dir_durable, write_atomic};
use fl_base::paths::SessionPaths;
use fl_base::redact::Redactor;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_ports::{PageArchive, PageSink};

use archive::Archive;
pub use archive::InitialPages;
pub(crate) use files::copy_page_archive;
use files::{directory, page_numbers};

/// The secrets of the moment that must not reach a page.
pub type KnownSecrets = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

/// The pages of one session on disk. A summary commits its page: an interrupted transcript alone
/// is no page.
pub struct SessionPages {
    archive: Arc<Archive>,
    secrets: KnownSecrets,
}

impl SessionPages {
    /// With `initial` only those pages and the ones written here can be read, so an edited chat
    /// never sees the pages of another branch.
    pub fn new(paths: SessionPaths, secrets: KnownSecrets, initial: Option<InitialPages>) -> Self {
        Self {
            archive: Arc::new(Archive::new(paths, initial)),
            secrets,
        }
    }
}

impl PageSink for SessionPages {
    fn write(
        &self,
        page: u32,
        markdown: String,
        transcript: Option<String>,
        signal: Abort,
    ) -> BoxFuture<'_, Result<Option<PathBuf>>> {
        Box::pin(async move {
            if page < 1 {
                return Err(Error::invalid("Invalid page number"));
            }
            signal.check()?;
            let paths = &self.archive.paths;
            create_dir_durable(&paths.pages, None)?;
            let root = directory(paths)?;
            let redactor = Redactor::new(&(self.secrets)());
            let save = |name: String, text: String| {
                let text = redactor.string(&text).into_owned().into_bytes();
                write_atomic(&root.join(name), text, Some(0o600), &signal)
            };
            if let Some(transcript) = transcript {
                save(format!("{page}.transcript.md"), transcript).await?;
            }
            save(format!("{page}.md"), markdown).await?;
            self.archive.add(page.into());
            Ok(Some(root.join(format!("{page}.md"))))
        })
    }

    fn count(&self) -> BoxFuture<'_, Result<u32>> {
        let last =
            page_numbers(&self.archive.paths).map(|pages| pages.last().copied().unwrap_or(0));
        let count = last.map(|last| u32::try_from(last).unwrap_or(u32::MAX));
        Box::pin(std::future::ready(count))
    }

    fn logs_dir(&self) -> Option<PathBuf> {
        Some(self.archive.paths.logs.clone())
    }

    fn archive(&self) -> Option<Arc<dyn PageArchive>> {
        Some(Arc::clone(&self.archive) as Arc<dyn PageArchive>)
    }
}
