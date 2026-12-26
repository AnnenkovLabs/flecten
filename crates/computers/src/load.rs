//! How busy this computer is.

use std::sync::Arc;
use std::time::Duration;

use fl_proto_services::computers::ComputerLoad;
use tokio::time::{Instant, interval_at, sleep};

mod system;

/// How often the load is read, and so how often a change of it is told at most.
const EVERY: Duration = Duration::from_secs(15);
/// The first load needs two samples of the CPU a moment apart.
const FIRST: Duration = Duration::from_millis(250);
const STEP: f64 = 0.05;

fn share(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// Ends the watching when dropped.
pub struct LoadWatch(tokio::task::JoinHandle<()>);

impl Drop for LoadWatch {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Reads the load shortly after the start and then every 15 s, telling it when it moved by more
/// than a little. `tick` runs with every read.
pub fn watch_load(
    running: Arc<dyn Fn() -> u64 + Send + Sync>,
    moved: Arc<dyn Fn(ComputerLoad) + Send + Sync>,
    tick: Arc<dyn Fn() + Send + Sync>,
) -> LoadWatch {
    let start = Instant::now();
    let mut before = system::cpu_ticks();
    let mut told: Option<ComputerLoad> = None;
    let mut read = move || {
        let now = system::cpu_ticks();
        let total = now.total.saturating_sub(before.total);
        let idle = now.idle.saturating_sub(before.idle);
        before = now;
        let load = ComputerLoad {
            cores: std::thread::available_parallelism().map_or(1, |n| n.get() as u64),
            cpu: if total > 0 {
                share(1.0 - idle as f64 / total as f64)
            } else {
                0.0
            },
            // ponytail: free memory on macOS leaves out what the system would give back.
            memory: share(system::free_memory()),
            running: running(),
        };
        let changed = told.as_ref().is_none_or(|told| {
            told.running != load.running
                || (told.cpu - load.cpu).abs() > STEP
                || (told.memory - load.memory).abs() > STEP
        });
        if changed {
            told = Some(load.clone());
            moved(load);
        }
        tick();
    };
    LoadWatch(fl_base::task::spawn(
        "load",
        Box::pin(async move {
            let mut every = interval_at(start + EVERY, EVERY);
            sleep(FIRST).await;
            read();
            loop {
                every.tick().await;
                read();
            }
        }),
    ))
}
