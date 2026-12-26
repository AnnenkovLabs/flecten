//! One recognition process and its answers.

use fl_base::{Abort, Error, Result, utf16};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout};

const MAX_REPLY: u64 = 1_000_000;

pub(super) struct Host {
    pub child: Child,
    pub stdin: Option<ChildStdin>,
    pub stdout: BufReader<ChildStdout>,
}

pub(super) fn stopped() -> Error {
    Error::invalid("The speech engine stopped unexpectedly.")
}

impl Host {
    pub fn running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// The next line that is JSON; a driver may print lines of its own between the answers.
    async fn answer(&mut self) -> Result<serde_json::Value> {
        let mut left = MAX_REPLY;
        loop {
            let mut line = Vec::new();
            let read = (&mut self.stdout)
                .take(left)
                .read_until(b'\n', &mut line)
                .await
                .map_err(|_| stopped())?;
            left -= read as u64;
            if line.ends_with(b"\n") {
                if let Ok(value) = serde_json::from_slice(&line) {
                    return Ok(value);
                }
            } else if left == 0 {
                return Err(Error::invalid(
                    "The speech engine answered with too much text.",
                ));
            } else {
                return Err(stopped());
            }
        }
    }

    async fn exchange(&mut self, audio: Option<&[u8]>, more: bool) -> Result<serde_json::Value> {
        // A host that already failed closed its input; its output says why.
        if let (Some(audio), Some(stdin)) = (audio, self.stdin.as_mut()) {
            let size = (audio.len() as u32).to_le_bytes();
            if stdin.write_all(&size).await.is_ok() && stdin.write_all(audio).await.is_ok() {
                let _ = stdin.flush().await;
            }
        }
        if !more {
            self.stdin = None;
        }
        let value = self.answer().await?;
        if !more {
            let _ = self.child.wait().await;
        }
        match value["error"].as_str() {
            Some(error) => Err(Error::invalid(utf16::slice(error, 0, 8192))),
            None => Ok(value),
        }
    }

    /// The next answer. With `more` the host stays for another recording.
    pub async fn ask(
        &mut self,
        signal: &Abort,
        audio: Option<&[u8]>,
        more: bool,
    ) -> Result<serde_json::Value> {
        let answered = tokio::select! {
            biased;
            reason = signal.cancelled() => Err(reason),
            answer = self.exchange(audio, more) => answer,
        };
        if answered.is_err() {
            let _ = self.child.kill().await;
        }
        signal.check()?;
        answered
    }
}
