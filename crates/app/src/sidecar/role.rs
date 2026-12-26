//! One process works in a workspace; every other one passes its commands on to it and takes over
//! when it ends.

use std::path::Path;
use std::sync::Arc;

use fl_base::fs::ProcessLock;
use fl_base::{Abort, Result};
use fl_session_host::{
    Acquired, AttachedBroker, AttachedForwarder, ForwarderOptions, acquire_or_attach,
};
use fl_store::project_lock::LOCK_WAIT;

use super::input::{Incoming, Lines};
use super::output::{Output, Sink};

/// Passes the commands on until the first process ends. True when this process has to end too.
async fn forward(
    broker: AttachedBroker,
    lines: &mut Lines,
    output: &Arc<Output>,
    stop: &Abort,
) -> bool {
    let (local, sink) = (output.clone(), Sink::Local(output.clone()));
    let forwarder = AttachedForwarder::start(
        broker,
        ForwarderOptions {
            write_line: Box::new(move |line| local.write_line(line)),
            on_request_error: Box::new(move |id, message| sink.reject(id, message)),
        },
    );
    loop {
        tokio::select! {
            // What came before the end of the input is passed on first.
            biased;
            () = forwarder.closed() => {
                forwarder.reject_pending("Primary sidecar disconnected before completing the request");
                return false;
            }
            Some(incoming) = lines.recv() => {
                if let Incoming::Line(line, _) = incoming {
                    forwarder.send(&line);
                }
            }
            _ = stop.cancelled() => {
                forwarder.reject_pending("Sidecar shutting down before primary completed the request");
                forwarder.close();
                return true;
            }
        }
    }
}

/// Resolves when this process has the workspace to itself, or with nothing when it has to end.
pub(super) async fn become_primary(
    cwd: &Path,
    lines: &mut Lines,
    output: &Arc<Output>,
    stop: &Abort,
) -> Result<Option<ProcessLock>> {
    loop {
        let acquired = tokio::select! {
            biased;
            _ = stop.cancelled() => return Ok(None),
            acquired = acquire_or_attach(cwd, LOCK_WAIT) => acquired?,
        };
        match acquired {
            Acquired::Primary(lock) => return Ok(Some(lock)),
            Acquired::Attached { broker, .. } => {
                if forward(broker, lines, output, stop).await {
                    return Ok(None);
                }
            }
        }
    }
}
