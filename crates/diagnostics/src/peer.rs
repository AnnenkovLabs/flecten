//! A server process that speaks on its standard streams: it takes messages and answers in frames
//! with a `Content-Length` header.

use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use fl_base::Abort;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::oneshot;

use crate::progress::Progress;

const MAX_FRAME_BYTES: usize = 64 << 20;
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

/// The one message somebody waits for.
pub(crate) enum Want {
    /// The response to the JSON-RPC request with this id.
    Response(i64),
    /// The response to the `tsserver` request with this sequence number.
    TsResponse(i64),
}

/// Why no answer came.
pub(crate) enum NoReply {
    Aborted,
    Timeout,
    /// The server answered that it cannot do this; nothing is wrong with it.
    Refused,
    /// The server ended.
    Failed,
}

type Slot = Arc<Mutex<Option<(Want, oneshot::Sender<Option<Value>>)>>>;
type Input = Arc<tokio::sync::Mutex<ChildStdin>>;

pub(crate) struct Peer {
    child: Child,
    input: Input,
    slot: Slot,
    pub(crate) progress: Arc<Progress>,
}

/// An answer that is still to come.
pub(crate) struct Reply(oneshot::Receiver<Option<Value>>);

impl Reply {
    pub(crate) async fn wait(self, limit: Duration, signal: &Abort) -> Result<Value, NoReply> {
        tokio::select! {
            biased;
            answer = tokio::time::timeout(limit, self.0) => match answer {
                Ok(Ok(Some(value))) => Ok(value),
                Ok(Ok(None)) => Err(NoReply::Refused),
                Ok(Err(_)) => Err(NoReply::Failed),
                Err(_) => Err(NoReply::Timeout),
            },
            _ = signal.cancelled() => Err(NoReply::Aborted),
        }
    }
}

fn locked(
    slot: &Slot,
) -> std::sync::MutexGuard<'_, Option<(Want, oneshot::Sender<Option<Value>>)>> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Peer {
    /// `environment`: a Python environment whose programs come before those of the machine.
    pub(crate) fn spawn(
        command: &[OsString],
        cwd: &Path,
        environment: Option<&Path>,
    ) -> std::io::Result<Self> {
        let (program, args) = command
            .split_first()
            .ok_or(std::io::ErrorKind::InvalidInput)?;
        let mut command = Command::new(program);
        command
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if let Some(environment) = environment {
            let programs = environment.join(if cfg!(windows) { "Scripts" } else { "bin" });
            let path = std::env::var_os("PATH").unwrap_or_default();
            let paths = std::iter::once(programs).chain(std::env::split_paths(&path));
            if let Ok(path) = std::env::join_paths(paths) {
                command.env("PATH", path).env("VIRTUAL_ENV", environment);
            }
        }
        #[cfg(windows)]
        command.creation_flags(0x0800_0000);
        let mut child = command.spawn()?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(std::io::ErrorKind::BrokenPipe.into());
        };
        let input: Input = Arc::new(tokio::sync::Mutex::new(input));
        let slot: Slot = Arc::default();
        let progress: Arc<Progress> = Arc::default();
        fl_base::task::spawn(
            "language-server-output",
            Box::pin(read_loop(
                output,
                input.clone(),
                slot.clone(),
                progress.clone(),
            )),
        );
        Ok(Self {
            child,
            input,
            slot,
            progress,
        })
    }

    /// Whether the process still runs.
    pub(crate) fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Registers what to wait for; call it before the message that brings it.
    pub(crate) fn expect(&self, want: Want) -> Reply {
        let (send, receive) = oneshot::channel();
        *locked(&self.slot) = Some((want, send));
        Reply(receive)
    }

    /// One JSON-RPC message with its frame header.
    pub(crate) async fn send_framed(&self, message: &Value) -> bool {
        write(&self.input, frame(message)).await
    }

    /// One message on its own line.
    pub(crate) async fn send_line(&self, message: &Value) -> bool {
        write(&self.input, format!("{message}\n").into_bytes()).await
    }

    /// Asks the process to end and resolves once it has.
    pub(crate) async fn end(mut self) {
        fl_base::process::end_process(&mut self.child).await;
    }
}

fn frame(message: &Value) -> Vec<u8> {
    let body = message.to_string();
    format!("Content-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
}

async fn write(input: &Input, data: Vec<u8>) -> bool {
    let work = async {
        let mut input = input.lock().await;
        input.write_all(&data).await?;
        input.flush().await
    };
    matches!(tokio::time::timeout(WRITE_TIMEOUT, work).await, Ok(Ok(())))
}

async fn read_frame<R: AsyncRead + Unpin>(reader: &mut BufReader<R>) -> Option<Vec<u8>> {
    let mut length = None;
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line).await.ok()? == 0 {
            return None;
        }
        let header = String::from_utf8_lossy(&line);
        let header = header.trim();
        if header.is_empty() {
            if let Some(length) = length {
                if length > MAX_FRAME_BYTES {
                    return None;
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).await.ok()?;
                return Some(body);
            }
        } else if let Some((name, value)) = header.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<usize>().ok();
        }
    }
}

async fn read_loop<R: AsyncRead + Unpin>(
    output: R,
    input: Input,
    slot: Slot,
    progress: Arc<Progress>,
) {
    let mut reader = BufReader::new(output);
    while let Some(body) = read_frame(&mut reader).await {
        let Ok(message) = serde_json::from_slice::<Value>(&body) else {
            continue;
        };
        // A request of the server: its ids are its own, so it is told apart by the method.
        if message["method"].is_string() && !message["id"].is_null() {
            write(&input, frame(&answer(&message))).await;
            continue;
        }
        if message["method"].is_string() {
            progress.take(&message, names);
            continue;
        }
        let mut waiting = locked(&slot);
        let Some((want, _)) = waiting.as_ref() else {
            continue;
        };
        if let Some(value) = take(want, &message)
            && let Some((_, send)) = waiting.take()
        {
            let _ = send.send(value);
        }
    }
    locked(&slot).take();
    progress.end();
}

/// The answer to a request of a server: nothing is configured here.
fn answer(request: &Value) -> Value {
    let id = &request["id"];
    match request["method"].as_str().unwrap_or_default() {
        "workspace/configuration" => {
            let count = request["params"]["items"].as_array().map_or(0, Vec::len);
            json!({"jsonrpc": "2.0", "id": id, "result": vec![Value::Null; count]})
        }
        "client/registerCapability"
        | "client/unregisterCapability"
        | "window/workDoneProgress/create" => json!({"jsonrpc": "2.0", "id": id, "result": null}),
        _ => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {"code": -32601, "message": "method not supported"},
        }),
    }
}

/// `Some` when the message is the wanted one; `Some(None)` when it says that the request failed.
fn take(want: &Want, message: &Value) -> Option<Option<Value>> {
    match want {
        Want::Response(id) => (message["method"].is_null() && message["id"].as_i64() == Some(*id))
            .then(|| {
                message["error"]
                    .is_null()
                    .then(|| message["result"].clone())
            }),
        Want::TsResponse(seq) => (message["type"] == "response"
            && message["request_seq"].as_i64() == Some(*seq))
        .then(|| (message["success"] != false).then(|| message["body"].clone())),
    }
}

/// Whether the URI names the file, however the server spelled it.
fn names(uri: &str, file: &Path) -> bool {
    let Some(path) = url::Url::parse(uri)
        .ok()
        .and_then(|url| url.to_file_path().ok())
    else {
        return false;
    };
    path == file
        || (cfg!(windows)
            && path.to_string_lossy().to_lowercase() == file.to_string_lossy().to_lowercase())
        || matches!(
            (path.canonicalize(), file.canonicalize()),
            (Ok(left), Ok(right)) if left == right
        )
}

/// The `file:` URI of an absolute path.
pub(crate) fn file_uri(path: &Path) -> String {
    url::Url::from_file_path(path)
        .map_or_else(|()| path.to_string_lossy().into_owned(), String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reads_frames_and_skips_headers_without_a_length() {
        let data: &[u8] = b"noise\r\n\r\nContent-Type: x\r\nContent-Length: 2\r\n\r\n{}tail";
        let mut reader = BufReader::new(data);
        assert_eq!(read_frame(&mut reader).await, Some(b"{}".to_vec()));
        assert_eq!(read_frame(&mut reader).await, None);
    }

    #[test]
    fn a_request_of_the_server_is_not_a_response() {
        let want = Want::Response(1);
        let request =
            json!({"id": 1, "method": "workspace/configuration", "params": {"items": [1, 2]}});
        assert!(take(&want, &request).is_none());
        assert_eq!(answer(&request)["result"], json!([null, null]));
        assert_eq!(
            take(&want, &json!({"id": 1, "result": 5})),
            Some(Some(json!(5)))
        );
        assert_eq!(take(&want, &json!({"id": 1, "error": {}})), Some(None));
    }

    #[test]
    fn a_reencoded_uri_names_the_same_file() {
        let file = fl_base::testing::absolute("/tmp/a b/x.py");
        let drive = if cfg!(windows) { "/C:" } else { "" };
        let is_named = |path: &str| names(&format!("file://{drive}{path}"), Path::new(&file));
        assert!(is_named("/tmp/a%20b/x%2Epy"));
        assert!(!is_named("/tmp/other.py"));
    }
}
