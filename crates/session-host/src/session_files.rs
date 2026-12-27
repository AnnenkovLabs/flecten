//! Connects a session with everything the workspace keeps of it on the disk.

use std::sync::Arc;

use fl_base::paths::{project_paths, session_paths};
use fl_ports::{SessionLogs, SessionOptions};
use fl_store::attachments::{load_session_media, save_media_with_limit};
use fl_store::queue::save_queue;

use crate::SessionStorage;
use crate::session_pages::session_pages;
use crate::session_replay::{ReplaySkills, session_model_history};

/// Fills the options of a session that read and write its journal, pages, attachments and queue.
/// Its history gives back the approvals to the permissions that the options have now.
pub fn connect_session_files(
    storage: &Arc<SessionStorage>,
    replay_skills: ReplaySkills,
    options: &mut SessionOptions,
) {
    let cwd = storage.cwd().to_owned();
    options.pages = Some(session_pages(storage));
    options.log_dir = {
        let cwd = cwd.clone();
        Arc::new(move |id| match session_paths(&cwd, id) {
            Ok(paths) => paths.logs,
            Err(_) => project_paths(&cwd)
                .flecten
                .join("sessions")
                .join(id)
                .join("logs"),
        })
    };
    options.save_media = {
        let cwd = cwd.clone();
        Some(Arc::new(move |id, parts, limit| {
            save_media_with_limit(&cwd, &id, parts, limit)
        }))
    };
    options.load_media = {
        let cwd = cwd.clone();
        Some(Arc::new(move |id, references| {
            load_session_media(&cwd, &id, references)
        }))
    };
    options.save_queue = Some(Arc::new(move |id, queue| save_queue(&cwd, &id, queue)));

    let logs = Arc::clone(storage);
    options.read_journal = Some(Arc::new(move |id| {
        let logs = Arc::clone(&logs);
        Box::pin(async move {
            let events = logs.read(&id).await?;
            Ok(events.into_iter().map(|timed| timed.event).collect())
        })
    }));
    let logs = Arc::clone(storage);
    let permissions = options.permissions.clone();
    options.load_history = Some(Arc::new(move |id| {
        let (logs, skills) = (Arc::clone(&logs), Arc::clone(&replay_skills));
        let permissions = permissions.clone();
        Box::pin(async move {
            session_model_history(logs.cwd(), &id, &*logs, &skills, permissions.as_deref()).await
        })
    }));
    let logs = Arc::clone(storage);
    options.on_event = Some(Arc::new(move |event| logs.write(event)));
}
