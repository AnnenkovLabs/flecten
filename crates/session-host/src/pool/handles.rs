//! Making, finding and closing the handles of sessions.

use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Error, Result, codes, task};
use fl_events::{Event, EventKind};

use super::Inner;
use super::hosted::Hosted;
use crate::leaf::leaf;

impl Inner {
    /// The handle of a session, made and bound to it when it is not open.
    pub(super) async fn open(self: &Arc<Self>, session_id: &str) -> Result<Arc<Hosted>> {
        if let Some(known) = self.known(session_id) {
            return Ok(known);
        }
        let _turn = self.creating.turn(&Abort::new()).await?;
        if let Some(known) = self.known(session_id) {
            return Ok(known);
        }
        let hosted = self.build(Some(session_id)).await?;
        self.lock().register(session_id, &hosted);
        Ok(hosted)
    }

    /// The handle for a new chat. With `take` it belongs to the caller; otherwise the next caller
    /// gets the same.
    pub(super) async fn fresh(self: &Arc<Self>, take: bool) -> Result<Arc<Hosted>> {
        let _making = self.fresh.lock().await;
        let waiting = self.lock().fresh.clone();
        let usable =
            waiting.filter(|hosted| !hosted.is_closed() && hosted.handle.session_id().is_none());
        let hosted = match usable {
            Some(hosted) => hosted,
            None => self.build(None).await?,
        };
        self.lock().fresh = (!take).then(|| Arc::clone(&hosted));
        Ok(hosted)
    }

    async fn build(self: &Arc<Self>, session_id: Option<&str>) -> Result<Arc<Hosted>> {
        let handle = self.factory.create(session_id.map(str::to_owned)).await?;
        let hosted = Arc::new(Hosted::new(handle));
        let (pool, this) = (Arc::downgrade(self), Arc::downgrade(&hosted));
        let events = hosted.handle.subscribe(Arc::new(move |event| {
            if let (Some(pool), Some(hosted)) = (pool.upgrade(), this.upgrade()) {
                pool.heard(&hosted, event);
            }
        }));
        let _ = hosted.events.set(events);
        let disposed = {
            let mut sessions = self.lock();
            sessions.mark_used(&hosted);
            sessions.disposed
        };
        if disposed {
            hosted.close();
            hosted.handle.dispose().await;
            return Err(Error::new(codes::CANCELLED, "The project is closed"));
        }
        Ok(hosted)
    }

    fn heard(self: &Arc<Self>, hosted: &Arc<Hosted>, event: &Event) {
        if matches!(leaf(event).kind, EventKind::SessionStarted(_)) {
            let mut sessions = self.lock();
            if matches!(event.kind, EventKind::SessionStarted(_)) {
                sessions.register(&event.session_id, hosted);
            }
            // From here on the handle itself tells that it is busy.
            sessions.slots.retain(|slot| {
                !slot
                    .hosted
                    .as_ref()
                    .is_some_and(|starting| Arc::ptr_eq(starting, hosted))
            });
        }
        self.stream.publish(event.clone());
        let ended = match &event.kind {
            EventKind::SessionFinished { .. } | EventKind::MessageFinished(_) => true,
            EventKind::WorkerEvent { event } => {
                matches!(event.kind, EventKind::SessionFinished { .. })
            }
            _ => false,
        };
        if ended {
            self.answer_summaries();
        }
    }

    pub(super) fn close(self: &Arc<Self>, session_id: &str) -> BoxFuture<'static, Result<()>> {
        let ended = self.end(session_id, false);
        Box::pin(async move { ended.await.map(drop) })
    }

    /// Closes a session. With `hands_over` its open terminals go on; tells whether there are any.
    pub(super) fn end(
        self: &Arc<Self>,
        session_id: &str,
        hands_over: bool,
    ) -> BoxFuture<'static, Result<bool>> {
        let hosted = {
            let mut sessions = self.lock();
            sessions.touch(session_id);
            sessions.remove(session_id)
        };
        self.summaries.clear(session_id);
        self.stream.forget(session_id);
        let Some(hosted) = hosted else {
            return Box::pin(std::future::ready(Ok(false)));
        };
        task::detached(
            "session end",
            Box::pin(async move {
                if hands_over {
                    return Ok(hosted.handle.release().await);
                }
                hosted.handle.dispose().await;
                Ok(false)
            }),
        )
    }
}
