//! The queue of events and the requests that send it.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use fl_base::{BoxFuture, Error, Result};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::http::{http_client, post};

const FLUSH_INTERVAL: Duration = Duration::from_secs(15);
const BATCH_SIZE: usize = 25;
const MAX_QUEUE_SIZE: usize = 500;
const BASE_BACKOFF_MS: u64 = 30_000;
const MAX_BACKOFF_MS: u64 = 600_000;
const NON_RETRYABLE: [u16; 4] = [400, 401, 403, 413];

/// One event as the batch endpoint takes it.
#[derive(Debug, Clone, Serialize)]
pub struct PostHogBatchItem {
    pub event: String,
    pub distinct_id: String,
    pub timestamp: String,
    pub uuid: String,
    pub properties: Map<String, Value>,
}

/// Where events go right now.
#[derive(Debug, Clone)]
pub struct PostHogTarget {
    pub api_key: String,
    pub batch_url: String,
}

/// How a client is set up.
pub struct PostHogOptions {
    /// `None` while telemetry is off; the queue then waits.
    pub target: Box<dyn Fn() -> Option<PostHogTarget> + Send + Sync>,
    /// `None` is every 15 seconds, zero never.
    pub flush_interval: Option<Duration>,
    pub batch_size: Option<usize>,
    pub max_queue_size: Option<usize>,
    /// A clock in milliseconds; `None` is the monotonic clock.
    pub now_ms: Option<Box<dyn Fn() -> u64 + Send + Sync>>,
}

/// How one flush behaves.
#[derive(Debug, Clone, Copy, Default)]
pub struct FlushOptions {
    /// `None` is five seconds per request.
    pub timeout: Option<Duration>,
    pub throw_on_error: bool,
    pub bypass_backoff: bool,
}

#[derive(Default)]
struct Queue {
    /// Each item with its number, so a sent batch removes only itself.
    items: VecDeque<(u64, PostHogBatchItem)>,
    next: u64,
    failures: u32,
    backoff_until: u64,
}

struct Shared {
    options: PostHogOptions,
    queue: Mutex<Queue>,
    flushing: tokio::sync::Mutex<()>,
    http: Result<reqwest::Client>,
    started: Instant,
    closed: AtomicBool,
}

/// Batches events and sends them in the background.
pub struct PostHogClient {
    shared: Arc<Shared>,
    timer: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl Shared {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> u64 {
        match &self.options.now_ms {
            Some(now) => now(),
            None => self.started.elapsed().as_millis() as u64,
        }
    }

    fn record_failure(&self) {
        let now = self.now();
        let mut queue = self.queue();
        queue.failures += 1;
        let doubled = BASE_BACKOFF_MS.saturating_mul(1 << (queue.failures - 1).min(20));
        queue.backoff_until = now + doubled.min(MAX_BACKOFF_MS);
    }

    async fn flush(&self, options: FlushOptions) -> Result<()> {
        let (_guard, waited) = match self.flushing.try_lock() {
            Ok(guard) => (guard, false),
            Err(_) => (self.flushing.lock().await, true),
        };
        // A flush that waited for another one only goes on when its caller insists.
        if waited && !options.throw_on_error && !options.bypass_backoff {
            return Ok(());
        }
        self.run(options).await
    }

    async fn run(&self, options: FlushOptions) -> Result<()> {
        let Some(target) = (self.options.target)() else {
            return Ok(());
        };
        if !options.bypass_backoff && self.now() < self.queue().backoff_until {
            return Ok(());
        }
        let size = self.options.batch_size.unwrap_or(BATCH_SIZE);
        let timeout = options.timeout.unwrap_or(Duration::from_secs(5));
        let rounds = if options.bypass_backoff { 20 } else { 4 };
        for _ in 0..rounds {
            let (last, batch): (u64, Vec<Value>) = {
                let queue = self.queue();
                let batch = queue.items.iter().take(size);
                let last = batch.clone().next_back().map_or(0, |(number, _)| *number);
                (last, batch.map(|(_, item)| json!(item)).collect())
            };
            if batch.is_empty() {
                return Ok(());
            }
            let body = json!({
                "api_key": target.api_key,
                "historical_migration": false,
                "batch": batch,
            });
            let sent = match &self.http {
                Ok(client) => post(client, &target.batch_url, &body, timeout).await,
                Err(error) => Err(error.clone()),
            };
            let status = match sent {
                Ok(status) => status,
                Err(error) => {
                    self.record_failure();
                    return if options.throw_on_error {
                        Err(error)
                    } else {
                        Ok(())
                    };
                }
            };
            let failed = || Error::internal(format!("PostHog HTTP {}", status.as_u16()));
            let is_dropped = NON_RETRYABLE.contains(&status.as_u16());
            if status.is_success() || is_dropped {
                let mut queue = self.queue();
                queue.items.retain(|(number, _)| *number > last);
                if !is_dropped {
                    queue.failures = 0;
                    queue.backoff_until = 0;
                    continue;
                }
            } else {
                self.record_failure();
            }
            return if options.throw_on_error {
                Err(failed())
            } else {
                Ok(())
            };
        }
        Ok(())
    }
}

fn flush_in_background(shared: Arc<Shared>) {
    // Without a runtime the timer or the next flush sends the queue.
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async move {
            let _ = shared.flush(FlushOptions::default()).await;
        });
    }
}

async fn tick(shared: Weak<Shared>, every: Duration) {
    loop {
        tokio::time::sleep(every).await;
        let Some(shared) = shared.upgrade() else {
            return;
        };
        flush_in_background(shared);
    }
}

impl PostHogClient {
    /// The timer starts only inside a tokio runtime.
    pub fn new(options: PostHogOptions) -> Self {
        let every = options.flush_interval.unwrap_or(FLUSH_INTERVAL);
        let shared = Arc::new(Shared {
            options,
            queue: Mutex::new(Queue::default()),
            flushing: tokio::sync::Mutex::new(()),
            http: http_client(),
            started: Instant::now(),
            closed: AtomicBool::new(false),
        });
        let timer = tokio::runtime::Handle::try_current()
            .ok()
            .filter(|_| !every.is_zero())
            .map(|handle| handle.spawn(tick(Arc::downgrade(&shared), every)));
        Self {
            shared,
            timer: Mutex::new(timer),
        }
    }

    pub fn queue_length(&self) -> usize {
        self.shared.queue().items.len()
    }

    /// Adds an event; a full queue drops its oldest.
    pub fn enqueue(&self, item: PostHogBatchItem) {
        let shared = &self.shared;
        if shared.closed.load(Ordering::Relaxed) {
            return;
        }
        let max = shared.options.max_queue_size.unwrap_or(MAX_QUEUE_SIZE);
        let is_full_batch = {
            let mut queue = shared.queue();
            while queue.items.len() >= max.max(1) {
                queue.items.pop_front();
            }
            queue.next += 1;
            let number = queue.next;
            queue.items.push_back((number, item));
            queue.items.len() >= shared.options.batch_size.unwrap_or(BATCH_SIZE)
        };
        if is_full_batch {
            flush_in_background(shared.clone());
        }
    }

    pub fn clear(&self) {
        let mut queue = self.shared.queue();
        queue.items.clear();
        queue.failures = 0;
        queue.backoff_until = 0;
    }

    /// Starts a flush without making the caller wait.
    pub fn flush_in_background(&self) {
        flush_in_background(self.shared.clone());
    }

    /// Sends what is queued. Fails only with `throw_on_error`.
    pub fn flush(&self, options: FlushOptions) -> BoxFuture<'_, Result<()>> {
        Box::pin(self.shared.flush(options))
    }

    /// Stops the timer and sends what is left, for at most 2.5 seconds per request.
    pub fn shutdown(&self) -> BoxFuture<'_, ()> {
        self.shared.closed.store(true, Ordering::Relaxed);
        self.stop_timer();
        let options = FlushOptions {
            timeout: Some(Duration::from_millis(2500)),
            bypass_backoff: true,
            throw_on_error: false,
        };
        Box::pin(async move {
            let _ = self.shared.flush(options).await;
        })
    }

    fn stop_timer(&self) {
        let timer = self
            .timer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(timer) = timer {
            timer.abort();
        }
    }
}

impl Drop for PostHogClient {
    fn drop(&mut self) {
        self.stop_timer();
    }
}
