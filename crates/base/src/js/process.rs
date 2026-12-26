//! A helper process that serves the core over its pipes for as long as it is needed.

use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use serde_json::json;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc;

use super::JsCommand;
use super::peer::Peer;
use crate::lines::pump_lines;
use crate::process::end_process;
use crate::{Abort, Code, Error, Result, task, truncate};

/// How long the process may take to exit after it has cleaned up. Late work ends in this time.
const EXIT: Duration = Duration::from_secs(6);
/// Bytes of the last output kept for the reason why a process ended.
const TAIL: usize = 2000;

pub struct HelperProcess {
    pub peer: Arc<Peer>,
    /// The number of the process.
    pub id: Option<u32>,
    /// Ends the process at once.
    kill: Abort,
}

impl HelperProcess {
    /// `failed` is the code of its errors, and `stopped` says that it ended by itself, such as
    /// `The browser stopped`.
    pub fn start(command: JsCommand, folder: &Path, failed: Code, stopped: String) -> Result<Self> {
        let mut builder = Command::new(&command.program);
        builder
            .args(&command.args)
            .current_dir(folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        builder.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = builder
            .spawn()
            .map_err(|error| Error::file("start", &command.program, error))?;
        let id = child.id();
        let (write, lines) = mpsc::unbounded_channel();
        let peer = Peer::new(failed, write);
        if let Some(input) = child.stdin.take() {
            task::spawn("helper input", Box::pin(write_lines(input, lines)));
        }
        let kill = Abort::new();
        let ending = Ending {
            peer: Arc::downgrade(&peer),
            failed,
            stopped,
            kill: kill.clone(),
        };
        task::spawn("helper process", Box::pin(supervise(child, ending)));
        Ok(Self { peer, id, kill })
    }

    /// Lets the helper clean up and waits for the end of the process. An error is that of the
    /// clean-up; one that takes longer than `cleanup` ends with the code `TIMEOUT`.
    pub async fn close(&self, cleanup: Duration) -> Result<()> {
        let peer = &self.peer;
        let cleaned = if peer.ended.is_aborted() {
            Ok(())
        } else {
            let answer = peer.ask(peer.next_id(), "close", json!({}));
            let answer = tokio::time::timeout(cleanup, answer).await;
            answer
                .unwrap_or_else(|_| Err(Error::timeout(cleanup)))
                .map(drop)
        };
        peer.hang_up();
        if tokio::time::timeout(EXIT, peer.ended.cancelled())
            .await
            .is_err()
        {
            self.kill.cancel();
            peer.ended.cancelled().await;
        }
        cleaned
    }
}

async fn write_lines(mut input: ChildStdin, mut lines: mpsc::UnboundedReceiver<String>) {
    while let Some(line) = lines.recv().await {
        if input.write_all(line.as_bytes()).await.is_err() || input.flush().await.is_err() {
            return;
        }
    }
}

struct Ending {
    peer: Weak<Peer>,
    failed: Code,
    stopped: String,
    kill: Abort,
}

/// Reads the process until it ends. It holds no peer of its own: once nobody uses the helper, the
/// input closes and the process exits.
async fn supervise(mut child: Child, ending: Ending) {
    let Ending {
        peer,
        failed,
        stopped,
        kill,
    } = ending;
    let tail = Arc::new(Mutex::new(String::new()));
    let output = child.stdout.take().map(|output| {
        let peer = peer.clone();
        let on_line = move |line: &str| {
            if let Some(peer) = peer.upgrade() {
                peer.receive(line);
            }
        };
        pump_lines(
            Box::new(output),
            usize::MAX,
            Box::new(on_line),
            Box::new(|| {}),
        )
    });
    let errors = child.stderr.take().map(|errors| {
        let tail = Arc::clone(&tail);
        let on_line = move |line: &str| {
            let mut tail = tail.lock().unwrap_or_else(PoisonError::into_inner);
            tail.push_str(line);
            tail.push('\n');
            let kept = truncate::cut_tail(&tail, TAIL).to_owned();
            *tail = kept;
        };
        pump_lines(
            Box::new(errors),
            usize::MAX,
            Box::new(on_line),
            Box::new(|| {}),
        )
    });
    let read = async {
        // A program that the helper left behind may keep the pipes open, so the exit counts too.
        let pipes = async { tokio::join!(read_all(output), read_all(errors)) };
        tokio::select! {
            _ = pipes => {}
            _ = child.wait() => tokio::time::sleep(Duration::from_millis(50)).await,
            _ = kill.cancelled() => {}
        }
    };
    read.await;
    end_process(&mut child).await;
    if let Some(peer) = peer.upgrade() {
        let tail = tail.lock().unwrap_or_else(PoisonError::into_inner);
        let tail = Some(tail.trim()).filter(|tail| !tail.is_empty());
        let tail = tail.unwrap_or("it gave no reason");
        peer.end(Error::new(failed, format!("{stopped}: {tail}")));
    }
}

async fn read_all(pump: Option<impl Future<Output = Result<()>>>) {
    if let Some(pump) = pump {
        let _ = pump.await;
    }
}
