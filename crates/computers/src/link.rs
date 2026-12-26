//! One presence socket to a computer, over one way.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use fl_base::Abort;
use fl_proto_services::computers::ComputerFrame;
use futures_util::future::Either;
use tokio::sync::watch;

use crate::heartbeat::{Told, hold_presence, rest};
use crate::reach::{ReachOptions, reach_any};
use crate::routes::{Way, rank};
use crate::socket::peer_socket;
use crate::ssh::SshTunnel;

pub(crate) struct Link {
    pub(crate) id: u64,
    pub(crate) origin: String,
    pub(crate) way: Way,
    /// Epoch of the daemon that answered.
    pub(crate) epoch: String,
    pub(crate) stop: Abort,
    pub(crate) greeted: AtomicBool,
    /// Turns true with the hello of the other side, or when the socket ends without one.
    pub(crate) hello: watch::Sender<bool>,
    /// Holds, once the socket ended, whether it ever opened.
    pub(crate) done: watch::Sender<Option<bool>>,
}

impl Link {
    pub(crate) async fn hello(&self) {
        let _ = self.hello.subscribe().wait_for(|told| *told).await;
    }

    pub(crate) async fn done(&self) -> bool {
        let mut done = self.done.subscribe();
        let ended = done.wait_for(Option::is_some).await;
        ended.ok().and_then(|opened| *opened).unwrap_or(false)
    }
}

pub(crate) trait LinkEvents: Send + Sync {
    fn greeted(&self, link: &Arc<Link>, frame: ComputerFrame);
    fn frame(&self, link: &Arc<Link>, frame: ComputerFrame);
    fn latency(&self, link: &Arc<Link>, milliseconds: u64);
    fn ended(&self, link: &Arc<Link>);
}

/// Holds `/api/computer` until it drops. Online starts with the `hello` of the other side.
pub(crate) fn open_link(
    way: Way,
    origin: String,
    tunnel: Option<SshTunnel>,
    epoch: String,
    secret: &str,
    signal: &Abort,
    events: Arc<dyn LinkEvents>,
) -> Arc<Link> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let stop = Abort::new();
    let link = Arc::new(Link {
        id: NEXT.fetch_add(1, Ordering::Relaxed),
        origin,
        way,
        epoch,
        stop: stop.clone(),
        greeted: AtomicBool::new(false),
        hello: watch::Sender::new(false),
        done: watch::Sender::new(None),
    });
    let own = Abort::any(&[signal.clone(), stop.clone()]);
    if own.is_aborted() {
        link.hello.send_replace(true);
        link.done.send_replace(Some(false));
        return link;
    }
    let (socket, received) = peer_socket(&link.origin, "/api/computer", secret);
    let held = Arc::clone(&link);
    fl_base::task::spawn(
        "computer link",
        Box::pin(async move {
            let gone = match &tunnel {
                Some(tunnel) => Either::Left(tunnel.closed()),
                None => Either::Right(std::future::pending()),
            };
            let told = |told| match told {
                Told::Latency(milliseconds) => events.latency(&held, milliseconds),
                Told::Frame(frame @ ComputerFrame::Hello { .. }) => {
                    held.greeted.store(true, Ordering::SeqCst);
                    events.greeted(&held, frame);
                    held.hello.send_replace(true);
                }
                Told::Frame(frame) => events.frame(&held, frame),
            };
            let opened = hold_presence(socket, received, &own, gone, told).await;
            held.stop.cancel();
            drop(tunnel);
            events.ended(&held);
            held.hello.send_replace(true);
            held.done.send_replace(Some(opened));
        }),
    );
    link
}

/// What looking for a better way needs.
pub(crate) struct Better<'a> {
    pub(crate) every: Duration,
    /// Epoch of this daemon, so a way that leads back here is not taken.
    pub(crate) own: &'a str,
    pub(crate) ways: &'a (dyn Fn() -> Vec<Way> + Send + Sync),
    pub(crate) secret: &'a str,
    pub(crate) options: &'a ReachOptions,
    pub(crate) events: &'a Arc<dyn LinkEvents>,
}

/// Waits while the link lives, looking for a better way meanwhile. Answers the link of one that
/// took over, or nothing once this one ended.
pub(crate) async fn better_link(
    link: &Arc<Link>,
    signal: &Abort,
    better: &Better<'_>,
) -> Option<Arc<Link>> {
    let alive = Abort::any(&[signal.clone(), link.stop.clone()]);
    while !alive.is_aborted() {
        // Ends early after a sleep, which is when a better way is likely to have appeared.
        rest(better.every, &alive).await;
        if alive.is_aborted() {
            break;
        }
        let list: Vec<Way> = (better.ways)()
            .into_iter()
            .filter(|way| rank(way.kind) < rank(link.way.kind))
            .collect();
        if list.is_empty() {
            continue;
        }
        let attempt = signal.child();
        // A better way that does not answer yet leaves the one in use.
        if let Ok(answer) = reach_any(list, better.secret, &attempt, better.options).await
            && answer.probe.status().is_success()
        {
            let origin = answer.origin;
            if let Some(epoch) = daemon_epoch(answer.probe, &attempt).await
                && epoch != better.own
            {
                let next = open_link(
                    answer.way,
                    origin,
                    answer.tunnel,
                    epoch,
                    better.secret,
                    &attempt,
                    Arc::clone(better.events),
                );
                next.hello().await;
                if next.greeted.load(Ordering::SeqCst) {
                    return Some(next);
                }
            }
        }
        attempt.cancel();
    }
    None
}

/// The epoch of the daemon that answered the probe, nothing when it did not answer as one.
pub(crate) async fn daemon_epoch(probe: reqwest::Response, signal: &Abort) -> Option<String> {
    if !probe.status().is_success() {
        return None;
    }
    let session = crate::http::json(probe, signal).await.ok()?;
    let epoch = session["daemon"]["epoch"].as_str()?;
    Some(epoch.to_owned())
}
