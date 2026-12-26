//! The folder list of each computer, written at most once a minute.

use super::*;

impl ComputerStore {
    /// Writes a computer's folder list at most once a minute; only the latest one matters.
    pub(crate) fn keep_projects(self: &Arc<Self>, id: &str, projects: Vec<ComputerProject>) {
        let turn = {
            let mut state = lock(&self.state);
            if let Some((_, waiting)) = state.throttled.get_mut(id) {
                *waiting = Some(projects);
                return;
            }
            if state.kept.get(id) == Some(&line(&projects)) {
                return;
            }
            state.turn += 1;
            let turn = state.turn;
            state.throttled.insert(id.to_owned(), (turn, None));
            turn
        };
        fl_base::task::spawn("folder list", self.write_projects(id, projects));
        let store = Arc::downgrade(self);
        let id = id.to_owned();
        fl_base::task::spawn(
            "folder list throttle",
            Box::pin(async move {
                tokio::time::sleep(SNAPSHOT).await;
                let Some(store) = store.upgrade() else { return };
                let next = {
                    let mut state = lock(&store.state);
                    match state.throttled.get(&id) {
                        Some((own, _)) if *own == turn => {
                            state.throttled.remove(&id).and_then(|(_, next)| next)
                        }
                        _ => None,
                    }
                };
                if let Some(next) = next {
                    store.keep_projects(&id, next);
                }
            }),
        );
    }

    pub(super) fn write_projects(
        self: &Arc<Self>,
        id: &str,
        projects: Vec<ComputerProject>,
    ) -> BoxFuture<'static, ()> {
        let store = Arc::clone(self);
        let id = id.to_owned();
        // Queued now, so `stop` waits for this write.
        let waiting = turn(&self.writing);
        Box::pin(async move {
            let Ok(_turn) = waiting.await else { return };
            let text = line(&projects);
            {
                let state = lock(&store.state);
                if !state.saved.iter().any(|saved| saved.id == id)
                    || state.kept.get(&id) == Some(&text)
                {
                    return;
                }
            }
            match store.write(&format!("{id}.json"), text.clone()).await {
                Ok(()) => {
                    lock(&store.state).kept.insert(id, text);
                }
                Err(error) => (store.log)(&format!("computers: {}", redact(&error.to_string()))),
            }
        })
    }

    /// Writes a list still waiting for its minute, such as when the connection is lost.
    pub(crate) fn flush_projects(self: &Arc<Self>, id: &str) {
        let next = lock(&self.state)
            .throttled
            .get_mut(id)
            .and_then(|(_, next)| next.take());
        if let Some(next) = next {
            fl_base::task::spawn("folder list", self.write_projects(id, next));
        }
    }
}
