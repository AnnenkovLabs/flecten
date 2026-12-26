//! One synthesis process: it keeps the model loaded between answers and stops when unused.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::{Abort, Error, Result};
use fl_ports::SpeechBackend;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use super::process::PYTHON_ENV;
use super::synthesis::speech_command;
use super::wav::MAX_WAV_BYTES;
use crate::runner::lock;

const IDLE: Duration = Duration::from_secs(10 * 60);
const MAX_HEADER_BYTES: u64 = 1_000_000;

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(super) enum Request {
    Warm,
    #[serde(rename_all = "camelCase")]
    Speak {
        text: String,
        language: String,
        voice: String,
        speed: f64,
        max_bytes: usize,
    },
}

#[derive(Deserialize)]
struct Header {
    error: Option<String>,
    ready: Option<bool>,
    bytes: Option<usize>,
}

struct Worker {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

fn bad_reply() -> Error {
    Error::invalid("The speech engine sent an invalid reply.")
}

impl Worker {
    fn start(home: PathBuf, voice: &str) -> Result<Self> {
        let (python, args) = speech_command(&home, "serve", voice);
        let mut command = Command::new(python);
        command
            .args(args)
            .envs(PYTHON_ENV)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = command
            .spawn()
            .map_err(|error| Error::invalid(format!("The speech engine did not start: {error}")))?;
        match (child.stdin.take(), child.stdout.take()) {
            (Some(stdin), Some(stdout)) => Ok(Self {
                child,
                stdin,
                stdout: BufReader::new(stdout),
            }),
            _ => Err(Error::internal("the speech engine has no pipes")),
        }
    }

    /// The audio of one request, empty after `warm`. The inner error is the worker's own answer.
    async fn send(&mut self, request: &Request) -> Result<std::result::Result<Vec<u8>, String>> {
        let exited = || Error::invalid("The speech engine exited before replying.");
        let mut line = serde_json::to_vec(request).map_err(|e| Error::internal(e.to_string()))?;
        line.push(b'\n');
        self.stdin.write_all(&line).await.map_err(|_| exited())?;
        self.stdin.flush().await.map_err(|_| exited())?;
        let mut header = Vec::new();
        let mut limited = (&mut self.stdout).take(MAX_HEADER_BYTES);
        limited
            .read_until(b'\n', &mut header)
            .await
            .map_err(|_| exited())?;
        if header.pop() != Some(b'\n') {
            return Err(if header.len() as u64 + 1 >= MAX_HEADER_BYTES {
                Error::invalid("Speech engine reply header is too large.")
            } else {
                exited()
            });
        }
        let header: Header = serde_json::from_slice::<serde_json::Value>(&header)
            .ok()
            .and_then(|value| fl_base::json::from_value(value).ok())
            .ok_or_else(bad_reply)?;
        match header {
            Header {
                error: Some(error), ..
            } if error.len() <= 4 * 8192 => Ok(Err(error)),
            Header {
                ready: Some(true), ..
            } => Ok(Ok(Vec::new())),
            Header {
                bytes: Some(size @ 1..=MAX_WAV_BYTES),
                ..
            } => {
                let mut audio = vec![0; size];
                self.stdout
                    .read_exact(&mut audio)
                    .await
                    .map_err(|_| exited())?;
                Ok(Ok(audio))
            }
            _ => Err(bad_reply()),
        }
    }
}

#[derive(Default)]
struct Slot {
    worker: Option<Worker>,
    /// Counts requests, so an idle timer only stops a worker nobody used since.
    used: u64,
}

struct Generation {
    abort: Abort,
    /// A request of a killed process settles on its own queue.
    slot: Arc<tokio::sync::Mutex<Slot>>,
}

impl Default for Generation {
    fn default() -> Self {
        Self {
            abort: Abort::new(),
            slot: Arc::default(),
        }
    }
}

#[derive(Default)]
pub(super) struct SpeechProcess(Mutex<Generation>);

impl SpeechProcess {
    pub fn reset(&self) {
        let old = std::mem::take(&mut *lock(&self.0));
        old.abort.cancel();
        if let Ok(mut slot) = old.slot.try_lock() {
            slot.worker = None;
        }
    }

    pub async fn request(
        &self,
        home: PathBuf,
        voice: &str,
        request: Request,
        signal: &Abort,
        backend: &dyn SpeechBackend,
    ) -> Result<Vec<u8>> {
        let (generation, queue) = {
            let current = lock(&self.0);
            (current.abort.clone(), Arc::clone(&current.slot))
        };
        let current = Abort::any(&[signal.clone(), generation.clone()]);
        let mut slot = tokio::select! {
            biased;
            reason = current.cancelled() => return Err(reason),
            slot = Arc::clone(&queue).lock_owned() => slot,
        };
        slot.used += 1;
        let answered = async {
            let running = slot
                .worker
                .as_mut()
                .is_some_and(|w| matches!(w.child.try_wait(), Ok(None)));
            if !running {
                slot.worker = Some(Worker::start(home, voice)?);
            }
            let Some(worker) = slot.worker.as_mut() else {
                return Err(Error::internal("the speech engine did not start"));
            };
            tokio::select! {
                biased;
                reason = current.cancelled() => Err(reason),
                reply = worker.send(&request) => reply,
            }
        }
        .await;
        if answered.is_err()
            && let Some(mut worker) = slot.worker.take()
        {
            if let Some(pid) = worker.child.id() {
                backend.kill_tree(pid);
            }
            let _ = worker.child.kill().await;
        }
        if !generation.is_aborted() {
            let used = slot.used;
            drop(tokio::spawn(async move {
                tokio::time::sleep(IDLE).await;
                let mut slot = queue.lock().await;
                if slot.used == used {
                    slot.worker = None;
                }
            }));
        }
        current.check()?;
        answered?.map_err(Error::invalid)
    }
}
