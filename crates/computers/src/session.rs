//! The life of a connection: trying the ways, holding the best one, resting in between.

use std::sync::Arc;
use std::time::Duration;

use fl_base::hash::random_bytes;
use fl_base::time::now_iso;
use fl_base::{Abort, Result};
use fl_daemon_core::refused;
use fl_proto_services::computers::{ComputerErrorCode, ComputerFrame, ComputerStatus};
use tokio::time::Instant;

use crate::connection::Connection;
use crate::heartbeat::rest;
use crate::link::{Better, Link, LinkEvents, better_link, daemon_epoch, open_link};
use crate::reach::{ReachOptions, probe_peer, reach_any};
use crate::routes::{told_addresses, way_key};
use crate::store::LastWay;
use crate::util::{head, refusal};
use crate::wake::is_mac;

mod events;

const BACKOFF_SECONDS: [u64; 6] = [1, 2, 4, 8, 15, 30];
const OUTDATED: Duration = Duration::from_secs(5 * 60);
/// The first try after a live connection dropped.
const DROPPED: Duration = Duration::from_millis(200);
const BETTER: Duration = Duration::from_secs(60);
const WAKING_STEP: Duration = Duration::from_secs(3);

#[derive(PartialEq)]
enum Outcome {
    Online,
    Failed,
    Refused,
    Outdated,
}

impl Connection {
    pub(crate) async fn run(self: Arc<Self>) {
        let stop = self.stop.clone();
        let mut attempt = 0;
        while !stop.is_aborted() {
            self.set(ComputerStatus::Connecting, None);
            let mut reason = None;
            let outcome = match Arc::clone(&self).session(&stop).await {
                Ok(outcome) => outcome,
                Err(error) => {
                    reason = Some(
                        refused(&error).map_or(Some(ComputerErrorCode::Unreachable), |r| r.reason),
                    );
                    Outcome::Failed
                }
            };
            if stop.is_aborted() || outcome == Outcome::Refused {
                return;
            }
            if outcome != Outcome::Outdated {
                self.set(ComputerStatus::Offline, reason.flatten());
            }
            let step = BACKOFF_SECONDS[attempt.min(BACKOFF_SECONDS.len() - 1)];
            let mut delay = Duration::from_secs(step);
            if outcome == Outcome::Online {
                attempt = 0;
                delay = DROPPED;
            } else {
                attempt += 1;
            }
            let wake = Abort::new();
            {
                let mut state = self.state();
                if state
                    .waking_until
                    .is_some_and(|until| Instant::now() < until)
                {
                    delay = delay.min(WAKING_STEP);
                }
                state.wake = Some(wake.clone());
            }
            if outcome == Outcome::Outdated {
                delay = OUTDATED;
            }
            // Jitter keeps many computers from knocking at once.
            let spread = f64::from(u16::from_le_bytes(random_bytes::<2>())) / f64::from(u16::MAX);
            rest(
                delay.mul_f64(0.8 + spread * 0.4),
                &Abort::any(&[stop.clone(), wake]),
            )
            .await;
            self.state().wake = None;
        }
    }

    fn reach_options(self: &Arc<Self>) -> ReachOptions {
        let this = Arc::downgrade(self);
        ReachOptions {
            env: self.options.env.clone(),
            moved: Arc::new(move |route| match this.upgrade() {
                Some(connection) => connection.update(|saved| saved.route = route),
                None => Box::pin(std::future::ready(())),
            }),
        }
    }

    async fn session(self: Arc<Self>, stop: &Abort) -> Result<Outcome> {
        // The way that worked last goes first.
        let last = self
            .state()
            .saved
            .last
            .as_ref()
            .map(|last| last.key.clone());
        let mut list = self.ways();
        list.sort_by_key(|way| Some(way_key(way)) != last.as_deref());
        // Ending it ends the sockets and tunnels of every way of this session.
        let session = stop.child();
        let outcome = Arc::clone(&self).hold(list, &session).await;
        session.cancel();
        outcome
    }

    async fn hold(
        self: Arc<Self>,
        list: Vec<crate::routes::Way>,
        signal: &Abort,
    ) -> Result<Outcome> {
        let options = self.reach_options();
        let reached = reach_any(list, &self.secret, signal, &options).await?;
        let status = reached.probe.status().as_u16();
        if status == 401 {
            self.set(ComputerStatus::Refused, Some(ComputerErrorCode::Refused));
            return Ok(Outcome::Refused);
        }
        if !reached.probe.status().is_success() {
            return Err(refusal(
                ComputerErrorCode::Unreachable,
                format!("The computer answered {status}."),
            ));
        }
        let epoch = daemon_epoch(reached.probe, signal).await.ok_or_else(|| {
            refusal(
                ComputerErrorCode::Unreachable,
                "This is not a Flecten computer.",
            )
        })?;
        if epoch == self.options.epoch {
            self.set(
                ComputerStatus::Refused,
                Some(ComputerErrorCode::SelfAddress),
            );
            return Ok(Outcome::Refused);
        }
        let events: Arc<dyn LinkEvents> = self.clone();
        let mut link = open_link(
            reached.way,
            reached.origin,
            reached.tunnel,
            epoch,
            &self.secret,
            signal,
            Arc::clone(&events),
        );
        let ways = || self.ways();
        let better = Better {
            every: self.options.network.better.unwrap_or(BETTER),
            own: &self.options.epoch,
            ways: &ways,
            secret: &self.secret,
            options: &options,
            events: &events,
        };
        while let Some(next) = better_link(&link, signal, &better).await {
            link = next;
        }
        let opened = link.done().await;
        if link.greeted.load(std::sync::atomic::Ordering::SeqCst) {
            return Ok(Outcome::Online);
        }
        if opened || signal.is_aborted() {
            return Ok(Outcome::Failed);
        }
        // A Flecten too old for this has no such endpoint.
        let probe = probe_peer(&link.origin, &self.secret, signal, "/api/computer").await?;
        if probe.status().as_u16() != 404 {
            return Err(refusal(
                ComputerErrorCode::Unreachable,
                "The computer cannot be reached.",
            ));
        }
        self.set(ComputerStatus::Outdated, None);
        Ok(Outcome::Outdated)
    }
}
