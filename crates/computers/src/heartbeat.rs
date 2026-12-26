//! Keeping a presence socket alive, and resting between tries. Both notice that the computer slept.

use std::time::Duration;

use fl_base::Abort;
use fl_base::time::now_ms;
use fl_proto_services::computers::ComputerFrame;
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep, sleep_until};

use crate::pairing::PEER_TIMEOUT;
use crate::socket::{Event, Outgoing, PeerSocket};

const PING: Duration = Duration::from_secs(15);
const TICK: Duration = Duration::from_secs(5);
/// A gap between two ticks this long, in milliseconds, means the computer slept.
const SLEPT_MS: i64 = 10_000;
const WAKE: Duration = Duration::from_secs(4);
const PING_FRAME: &str = r#"{"type":"ping"}"#;

/// Waits `time`; ends early when the signal stops or the computer was asleep meanwhile.
pub(crate) async fn rest(time: Duration, signal: &Abort) {
    let end = Instant::now() + time;
    let mut last = now_ms();
    while !signal.is_aborted() && Instant::now() < end {
        let step = TICK.min(end.saturating_duration_since(Instant::now()));
        let _ = signal.sleep(step).await;
        if now_ms() - last > SLEPT_MS {
            return;
        }
        last = now_ms();
    }
}

/// What a presence socket tells.
pub(crate) enum Told {
    Frame(ComputerFrame),
    Latency(u64),
}

/// Keeps one `/api/computer` socket until it drops, the signal stops or `gone` resolves (its
/// tunnel closed). Answers whether it ever opened.
pub(crate) async fn hold_presence(
    socket: PeerSocket,
    mut events: mpsc::UnboundedReceiver<Event>,
    signal: &Abort,
    gone: impl Future<Output = ()>,
    mut told: impl FnMut(Told),
) -> bool {
    let mut opened = false;
    let mut answered = true;
    let mut sent = Instant::now();
    let opening = Instant::now() + PEER_TIMEOUT;
    let mut next_ping = Instant::now() + PING;
    let mut last = now_ms();
    let mut wake: Option<Instant> = None;
    tokio::pin!(gone);
    let ping = |answered: &mut bool, sent: &mut Instant| {
        *answered = false;
        *sent = Instant::now();
        socket.send(Outgoing::Text(PING_FRAME.to_owned()));
    };
    loop {
        tokio::select! {
            event = events.recv() => match event {
                None => break,
                Some(Event::Open) => {
                    opened = true;
                    next_ping = Instant::now() + PING;
                    last = now_ms();
                }
                Some(Event::Binary(_)) => {}
                Some(Event::Text(text)) => {
                    let frame = serde_json::from_str(&text).ok().and_then(|value| ComputerFrame::parse(value).ok());
                    match frame {
                        None => {}
                        Some(ComputerFrame::Pong) => {
                            answered = true;
                            told(Told::Latency(u64::try_from(sent.elapsed().as_millis()).unwrap_or(0)));
                        }
                        Some(frame) => {
                            // The first round trip is measured at once, not at the first tick.
                            let hello = matches!(frame, ComputerFrame::Hello { .. });
                            told(Told::Frame(frame));
                            if hello {
                                ping(&mut answered, &mut sent);
                            }
                        }
                    }
                }
            },
            _ = signal.cancelled() => break,
            () = &mut gone => break,
            () = sleep_until(opening), if !opened => break,
            () = sleep_until(next_ping), if opened => {
                if !answered {
                    break;
                }
                ping(&mut answered, &mut sent);
                next_ping += PING;
            }
            () = sleep(TICK), if opened => {
                if now_ms() - last > SLEPT_MS {
                    ping(&mut answered, &mut sent);
                    wake = Some(Instant::now() + WAKE);
                }
                last = now_ms();
            }
            () = sleep_until(wake.unwrap_or_else(Instant::now)), if wake.is_some() => {
                wake = None;
                if !answered {
                    break;
                }
            }
        }
    }
    socket.terminate();
    opened
}
