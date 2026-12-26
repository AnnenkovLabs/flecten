//! Writes the answer of a model from an async block, event by event.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::Poll;

use fl_base::{BoxFuture, Result};
use fl_events::provider::ModelEvent;
use fl_ports::ModelStream;
use futures_util::{StreamExt, stream};

/// Where the work behind a `model_stream` puts its events.
#[derive(Clone, Default)]
pub struct Emitter(Arc<Mutex<VecDeque<ModelEvent>>>);

impl Emitter {
    pub fn emit(&self, event: ModelEvent) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(event);
    }

    fn take(&self) -> Option<ModelEvent> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
    }
}

/// The events that `run` emits, then its error if it fails. The work goes on only while the
/// stream is read, and dropping the stream drops the work.
pub fn model_stream(
    run: Box<dyn FnOnce(Emitter) -> BoxFuture<'static, Result<()>>>,
) -> ModelStream {
    let events = Emitter::default();
    let mut work = Some(run(events.clone()));
    let mut failure = None;
    stream::poll_fn(move |context| {
        if let Some(event) = events.take() {
            return Poll::Ready(Some(Ok(event)));
        }
        let Some(running) = &mut work else {
            return Poll::Ready(failure.take().map(Err));
        };
        let ended = running.as_mut().poll(context);
        if let Poll::Ready(result) = ended {
            work = None;
            failure = result.err();
        }
        match (events.take(), &work) {
            (Some(event), _) => Poll::Ready(Some(Ok(event))),
            (None, Some(_)) => Poll::Pending,
            (None, None) => Poll::Ready(failure.take().map(Err)),
        }
    })
    .boxed()
}
