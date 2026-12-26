//! One request on the service's own API, stopped when it stops making progress.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use fl_base::{BoxFuture, Result};
use tokio::time::{Instant, sleep_until};

use crate::adapters;
use crate::context::{ContextOptions, ImageContext};
use crate::error::ImageErrorKind;
use crate::types::{ImageOutcome, ImageRequest, ImageService, ImageStep};

/// Runs one request. The proxy of `options` is replaced by the service's own.
pub fn generate_images<'a>(
    request: &'a ImageRequest,
    service: &'a ImageService,
    options: ContextOptions,
) -> BoxFuture<'a, Result<ImageOutcome>> {
    Box::pin(async move {
        let outer = options.signal.clone();
        let idle = outer.child();
        let limit = service.timeout;
        let deadline = Arc::new(Mutex::new(Instant::now() + limit));
        let progressed = {
            let deadline = Arc::clone(&deadline);
            move || {
                *deadline.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now() + limit;
            }
        };
        let report = {
            let progressed = progressed.clone();
            let forward = options.report;
            let seen = Mutex::new(HashMap::<usize, ImageStep>::new());
            move |step: ImageStep| {
                let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
                let last = seen.get(&step.index);
                // A service repeating the same status, or the same draft, is not moving.
                let moved = last.is_none_or(|last| {
                    last.stage != step.stage
                        || last.progress != step.progress
                        || (step.preview.is_some() && step.preview != last.preview)
                });
                if moved {
                    progressed();
                }
                let preview = step
                    .preview
                    .clone()
                    .or_else(|| last.and_then(|last| last.preview.clone()));
                seen.insert(
                    step.index,
                    ImageStep {
                        preview,
                        ..step.clone()
                    },
                );
                drop(seen);
                forward(step);
            }
        };
        let mut context = ImageContext::new(ContextOptions {
            signal: idle.clone(),
            proxy: service.proxy.clone(),
            network_problem: options.network_problem,
            report: Arc::new(report),
        });
        context.arrived = Arc::new(progressed);

        let seconds = (limit.as_millis() + 500) / 1000;
        let stalled = format!("{} made no progress for {seconds} seconds", service.name);
        // The signal is aborted, not the work dropped, so finished pictures are kept.
        let watchdog = async {
            loop {
                let at = *deadline.lock().unwrap_or_else(PoisonError::into_inner);
                if at <= Instant::now() {
                    break;
                }
                sleep_until(at).await;
            }
            idle.abort(ImageErrorKind::Timeout.error(stalled.clone()));
            std::future::pending::<Result<ImageOutcome>>().await
        };
        let result = tokio::select! {
            biased;
            result = adapters::run(request, service, &context) => result,
            result = watchdog => result,
        };
        result.map_err(|error| {
            if idle.is_aborted() && !outer.is_aborted() {
                ImageErrorKind::Timeout.error(stalled).with_source(error)
            } else {
                error
            }
        })
    })
}
