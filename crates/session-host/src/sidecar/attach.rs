//! The side of the second process: reaching the first one.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use fl_base::fs::{LockHolder, ProcessLock};
use fl_base::{Result, codes, task};
use fl_store::project_lock::{lock_project, read_project_lock};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::time::{Instant, sleep, timeout};

use super::ipc::{Outgoing, connect, write_lines};
use super::lines::{InputLine, LineReader};
use super::{BROKER_PROTOCOL_VERSION, MAX_IPC_LINE_BYTES};

const ATTACH_TIMEOUT: Duration = Duration::from_millis(1500);
const POLL: Duration = Duration::from_millis(100);

/// How this process may work in the workspace.
pub enum Acquired {
    /// It is the only one.
    Primary(ProcessLock),
    /// Another one is there and does the work.
    Attached {
        broker: AttachedBroker,
        holder_pid: u32,
    },
}

/// The connection to the process that holds the workspace. Dropping it ends the connection.
pub struct AttachedBroker {
    lines: LineReader,
    pub(super) outgoing: BrokerWriter,
}

#[derive(Clone)]
pub(super) struct BrokerWriter(UnboundedSender<Outgoing>);

#[derive(Deserialize)]
#[serde(tag = "type")]
enum Handshake {
    #[serde(rename = "attach.ok", rename_all = "camelCase")]
    Ok { protocol_version: u32 },
}

impl AttachedBroker {
    /// The next line that is not blank, or nothing once the connection is over.
    pub async fn next_line(&mut self) -> Option<String> {
        loop {
            match self.lines.next().await? {
                InputLine::Text(line) if line.trim().is_empty() => {}
                InputLine::Text(line) => return Some(line),
                InputLine::Tail(_) => return None,
                InputLine::Oversize => {
                    self.close();
                    return None;
                }
            }
        }
    }

    /// Sends a line. False when it is too long or the connection is over.
    pub fn send_line(&self, line: &str) -> bool {
        self.outgoing.send_line(line)
    }

    /// Ends the connection after what was sent so far.
    pub fn close(&self) {
        self.outgoing.close();
    }
}

impl BrokerWriter {
    pub(super) fn send_line(&self, line: &str) -> bool {
        line.len() <= MAX_IPC_LINE_BYTES
            && self
                .0
                .send(Outgoing::Line(Arc::from(format!("{line}\n"))))
                .is_ok()
    }

    pub(super) fn close(&self) {
        let _ = self.0.send(Outgoing::End);
    }
}

/// Takes the workspace, or attaches to the process that has it. Fails with `PROJECT_LOCKED` when a
/// living one keeps it for the whole time without letting this one attach.
pub async fn acquire_or_attach(cwd: &Path, wait: Duration) -> Result<Acquired> {
    let deadline = Instant::now() + wait;
    loop {
        let locked = match lock_project(cwd, Duration::ZERO).await {
            Ok(lock) => return Ok(Acquired::Primary(lock)),
            Err(error) if error.code == codes::PROJECT_LOCKED => error,
            Err(error) => return Err(error),
        };
        if let Some(holder) = read_project_lock(cwd)
            && let Some(broker) = connect_to_broker(&holder).await
        {
            return Ok(Acquired::Attached {
                broker,
                holder_pid: holder.pid,
            });
        }
        if Instant::now() >= deadline {
            return Err(locked);
        }
        sleep(POLL).await;
    }
}

/// Attaches to the process that the lock file names. `None` when it offers nothing, does not answer
/// in time or refuses.
pub async fn connect_to_broker(holder: &LockHolder) -> Option<AttachedBroker> {
    let (Some(address), Some(secret)) = (&holder.socket, &holder.secret) else {
        return None;
    };
    if holder.protocol_version != Some(BROKER_PROTOCOL_VERSION) {
        return None;
    }
    timeout(ATTACH_TIMEOUT, open(address, secret)).await.ok()?
}

async fn open(address: &str, secret: &str) -> Option<AttachedBroker> {
    let (reader, writer) = connect(address).await.ok()?;
    let (queue, waiting) = unbounded_channel();
    task::spawn("attached sidecar", Box::pin(write_lines(writer, waiting)));
    let mut broker = AttachedBroker {
        lines: LineReader::new(reader),
        outgoing: BrokerWriter(queue),
    };
    let auth = json!({
        "type": "attach.auth",
        "secret": secret,
        "protocolVersion": BROKER_PROTOCOL_VERSION,
    });
    broker.send_line(&auth.to_string());
    let answer = broker.next_line().await?;
    let Handshake::Ok { protocol_version } = fl_base::json::from_str(&answer).ok()?;
    (protocol_version > 0).then_some(broker)
}
