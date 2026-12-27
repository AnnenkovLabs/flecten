use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use fl_base::Result;
use indexmap::IndexMap;
use tokio::runtime::Handle;
use tokio::sync::{oneshot, watch};

use super::Stream;
use crate::event_ring::{EventRing, RingLimits};
use crate::problem::{ProblemCode, refuse};
use crate::restart_policy::RestartPolicy;
use crate::runtime_process::RuntimeProcess;
use crate::timer::Timer;
use crate::wire;

const EXITED: &str = "agent exited before completing the request";

/// Who waits for the answer to a command.
pub(super) enum Owner {
    Client(String),
    Waiter(oneshot::Sender<Result<String>>),
}

/// The place of the one runtime. The process is missing while the spawner is still at work.
pub(super) struct Slot {
    pub id: u64,
    pub process: Option<Arc<dyn RuntimeProcess>>,
}

pub(super) struct Stopping {
    pub done: watch::Receiver<bool>,
    /// Still here while the process that has to stop is not known.
    pub finish: Option<watch::Sender<bool>>,
}

pub(super) struct Queued {
    pub line: String,
    pub request_id: Option<String>,
}

pub(super) struct State {
    pub ring: EventRing,
    pub streams: Vec<Arc<Stream>>,
    pub pending: IndexMap<String, Owner>,
    /// Ids of the newest commands that came over a socket, answered or not.
    pub arrived: VecDeque<String>,
    /// Lines on the way to the runtime. While it stops they wait for the next one, which answers them.
    pub outbox: VecDeque<Queued>,
    /// Somebody is sending the outbox, so the lines leave in order.
    pub sending: bool,
    pub restarts: RestartPolicy,
    pub runtime: Option<Slot>,
    pub starts: u64,
    pub stopping: Option<Stopping>,
    /// Start again once the runtime has stopped.
    pub restart: bool,
    pub ready: bool,
    pub locked: Option<String>,
    /// Streams, requests and tasks that need the runtime.
    pub leases: usize,
    pub boot_cursor: u64,
    pub idle: Option<Timer>,
    pub closed: bool,
    pub draining: bool,
}

impl State {
    pub fn new(cursors: Arc<AtomicU64>, limits: RingLimits, runtime: Handle) -> Self {
        let ring = EventRing::new(cursors, limits);
        Self {
            boot_cursor: ring.head(),
            ring,
            streams: Vec::new(),
            pending: IndexMap::new(),
            arrived: VecDeque::new(),
            outbox: VecDeque::new(),
            sending: false,
            restarts: RestartPolicy::new(runtime),
            runtime: None,
            starts: 0,
            stopping: None,
            restart: false,
            ready: false,
            locked: None,
            leases: 0,
            idle: None,
            closed: false,
            draining: false,
        }
    }

    /// Keeps a message and hands it to the streams that may see it.
    pub fn append(&mut self, line: &str, client_id: Option<&str>) {
        let entry = self.ring.append(line, client_id);
        for stream in &self.streams {
            if entry.is_for(stream.client_id()) {
                stream.sink().deliver(&entry);
            }
        }
    }

    /// The runtime is gone: answers everyone who waits, except for what the next runtime gets when
    /// `keep_queued`.
    pub fn fail_pending(&mut self, keep_queued: bool) {
        let queued: HashSet<String> = match keep_queued {
            true => self
                .outbox
                .iter()
                .filter_map(|entry| entry.request_id.clone())
                .collect(),
            false => HashSet::new(),
        };
        for (request_id, owner) in std::mem::take(&mut self.pending) {
            if queued.contains(&request_id) {
                self.pending.insert(request_id, owner);
                continue;
            }
            match owner {
                Owner::Client(client_id) => {
                    let failed = wire::failed_response(&request_id, EXITED);
                    self.append(&wire::line(failed), Some(&client_id));
                }
                Owner::Waiter(waiter) => {
                    let _ = waiter.send(Err(refuse(502, ProblemCode::RuntimeExited, EXITED)));
                }
            }
        }
    }
}
