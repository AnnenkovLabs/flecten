//! Archived pages of a session, as far as its selected branch has them.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use fl_base::paths::session_paths;
use fl_base::{Abort, BoxFuture, Error, Result, codes};
use fl_events::EventKind;
use fl_ports::{PageArchive, PageSink, PageSinkSource, SessionLogs};
use fl_store::events::project_branches;
use fl_store::pages::{InitialPages, SessionPages};

use crate::SessionStorage;

/// Archives share the branch of the history the model sees; numbers of pages stay unique in all.
pub fn session_pages(storage: &Arc<SessionStorage>) -> PageSinkSource {
    let storage = Arc::clone(storage);
    Arc::new(move |session_id, history| {
        let paths = match session_paths(storage.cwd(), session_id) {
            Ok(paths) => paths,
            Err(error) => return Arc::new(NoFolder(error)),
        };
        let (logs, session_id) = (Arc::clone(&storage), session_id.to_owned());
        let history = history.unwrap_or(&session_id).to_owned();
        let initial: InitialPages = Box::new(move || {
            let (logs, session_id, history) = (logs.clone(), session_id.clone(), history.clone());
            Box::pin(async move { branch_pages(&*logs, &session_id, &history).await })
        });
        Arc::new(SessionPages::new(
            paths,
            Arc::clone(storage.secrets()),
            Some(initial),
        ))
    })
}

/// Pages that compactions of the session wrote, found in the journal of its chat.
async fn branch_pages(
    logs: &dyn SessionLogs,
    session_id: &str,
    history: &str,
) -> Result<BTreeSet<u64>> {
    let envelopes = match logs.envelopes(history).await {
        Err(error) if error.code == codes::NOT_FOUND => return Ok(BTreeSet::new()),
        read => read?,
    };
    let selected = project_branches(&envelopes)?.selected;
    let pages = selected.into_iter().filter_map(|index| {
        let stored = &envelopes[index].event;
        let event = match &stored.kind {
            EventKind::WorkerEvent { event } if history != session_id => event,
            _ => stored,
        };
        let EventKind::ContextCompacted(compacted) = &event.kind else {
            return None;
        };
        let page = compacted
            .page
            .or(compacted.context_summary.as_ref().map(|text| text.page));
        page.filter(|page| *page > 0 && event.session_id == session_id)
    });
    Ok(pages.collect())
}

/// Pages of a workspace whose folder is gone.
struct NoFolder(Error);

impl PageSink for NoFolder {
    fn write(
        &self,
        _page: u32,
        _markdown: String,
        _transcript: Option<String>,
        _signal: Abort,
    ) -> BoxFuture<'_, Result<Option<PathBuf>>> {
        Box::pin(std::future::ready(Err(self.0.clone())))
    }

    fn count(&self) -> BoxFuture<'_, Result<u32>> {
        Box::pin(std::future::ready(Err(self.0.clone())))
    }

    fn logs_dir(&self) -> Option<PathBuf> {
        None
    }

    fn archive(&self) -> Option<Arc<dyn PageArchive>> {
        None
    }
}
