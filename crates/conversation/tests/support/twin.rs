//! A Twin that decides with a closure and keeps what it was asked and taught.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use fl_base::{Abort, BoxFuture, Result};
use fl_ports::{Twin, TwinLesson};
use fl_proto_services::twin::{TwinDecision, TwinDelegateInput, TwinEpisode, TwinSnapshot};
use serde_json::{Value, json};

use super::lock;

type Decide = dyn Fn(usize, TwinDelegateInput, Abort) -> BoxFuture<'static, Result<TwinDecision>>
    + Send
    + Sync;

pub struct Watcher {
    decide: Box<Decide>,
    /// How many cases Twin has to speak from.
    entries: usize,
    looks: Mutex<Vec<TwinDelegateInput>>,
    pub episodes: Mutex<Vec<TwinEpisode>>,
    /// The user switched Twin off.
    pub off: AtomicBool,
}

/// A decision with a calm pass where `fields` say nothing else.
pub fn decision(fields: Value) -> TwinDecision {
    let mut decision = json!({
        "verdict": "pass", "voice": "", "instructions": "", "entryIds": [], "areas": [],
        "emotion": "calm", "usage": { "input": 1, "output": 1, "cached": 0 },
        "provider": "test", "model": "test",
    });
    for (name, value) in fields.as_object().expect("fields") {
        decision[name] = value.clone();
    }
    serde_json::from_value(decision).expect("a decision")
}

impl Watcher {
    /// The closure gets the number of the look from one on.
    pub fn new<F>(entries: usize, decide: F) -> Arc<Self>
    where
        F: Fn(usize, TwinDelegateInput, Abort) -> BoxFuture<'static, Result<TwinDecision>>
            + Send
            + Sync
            + 'static,
    {
        Arc::new(Self {
            decide: Box::new(decide),
            entries,
            looks: Mutex::default(),
            episodes: Mutex::default(),
            off: AtomicBool::new(false),
        })
    }

    pub fn looks(&self) -> Vec<TwinDelegateInput> {
        lock(&self.looks).clone()
    }
}

impl Twin for Watcher {
    fn snapshot(&self) -> BoxFuture<'static, Result<TwinSnapshot>> {
        let entry = json!({
            "id": "entry", "reaction": "like", "strength": 1, "voice": "", "summary": "Shorter",
            "content": "Made it shorter", "appliesWhen": "Reports", "before": "", "after": "",
            "basis": [], "revision": 1, "updatedAt": "2026-01-01T00:00:00.000Z",
            "evidence": [{
                "sourceId": "flecten", "sessionId": "s", "reference": "r", "quote": "q",
                "digest": "d",
            }],
        });
        let snapshot = json!({
            "enabled": !self.off.load(Ordering::SeqCst), "sources": [], "candidates": [],
            "entries": vec![entry; self.entries],
            "training": {
                "state": "idle", "message": "", "sessions": 0, "messages": 0,
                "usage": { "input": 0, "output": 0, "cached": 0 }, "provider": "", "model": "",
            },
            "limits": { "maxCandidates": 12, "maxProfileEntries": 200 },
        });
        let snapshot = serde_json::from_value(snapshot).expect("a snapshot");
        Box::pin(async move { Ok(snapshot) })
    }

    fn delegate(
        &self,
        input: TwinDelegateInput,
        signal: Abort,
    ) -> BoxFuture<'static, Result<TwinDecision>> {
        let number = {
            let mut looks = lock(&self.looks);
            looks.push(input.clone());
            looks.len()
        };
        (self.decide)(number, input, signal)
    }

    fn observe(
        &self,
        episode: TwinEpisode,
        _: Option<Abort>,
    ) -> BoxFuture<'static, Result<Option<TwinLesson>>> {
        lock(&self.episodes).push(episode);
        Box::pin(async { Ok(None) })
    }

    fn release(&self, _: &str) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}
