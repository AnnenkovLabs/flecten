//! The side of the first process: who is attached, and what each of them says and hears.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::fs::LockEndpoint;
use fl_base::hash::{hex, random_bytes, sha256_hex};
use fl_base::paths::{canonical_path, temp_dir};
use fl_base::{BoxFuture, Error, Result, env, task};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc::unbounded_channel;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::timeout;

use super::BROKER_PROTOCOL_VERSION;
use super::client::{BrokerClient, message_line};
use super::ipc::{Listener, Reader, Writer, write_lines};
use super::lines::{InputLine, LineReader};

const AUTH_TIMEOUT: Duration = Duration::from_secs(2);
/// How long a process that left or was refused gets to take its last messages.
const LAST_WORDS: Duration = Duration::from_secs(2);
/// Pause after a failed accept, as when the process has no file handles left.
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);
/// Socket paths may have about 100 bytes, and the name takes half of them.
const MAX_RUNTIME_DIR: usize = 48;
const MAX_TEMP_DIR: usize = 50;

/// Takes a line of an attached process.
pub type LineListener = Box<dyn Fn(String, &BrokerClient) + Send + Sync>;

/// What the broker needs from the process that starts it.
pub struct BrokerOptions {
    /// Folder of the workspace.
    pub cwd: PathBuf,
    /// Greets a process before any broadcast reaches it.
    pub on_attach: Box<dyn Fn(&BrokerClient) + Send + Sync>,
    /// Gets the lines in the order they came.
    pub on_line: LineListener,
}

/// Lets other processes of the user attach until it is closed or dropped.
pub struct SidecarBroker {
    endpoint: LockEndpoint,
    clients: Arc<Clients>,
    accepting: Mutex<Option<JoinHandle<()>>>,
}

#[derive(Default)]
struct Clients(Mutex<Vec<Attached>>);

struct Attached {
    client: BrokerClient,
    /// Broadcasts that wait for the greeting.
    held: Option<Vec<Arc<str>>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Auth {
    #[serde(rename = "type")]
    kind: String,
    secret: String,
    protocol_version: u32,
}

impl SidecarBroker {
    /// Opens the socket. Its endpoint goes into the lock file of the workspace, which only the user
    /// can read.
    pub fn start(options: BrokerOptions) -> Result<Self> {
        let address = socket_address(&options)?;
        let endpoint = LockEndpoint {
            socket: address.clone(),
            secret: hex(&random_bytes::<32>()),
            protocol_version: BROKER_PROTOCOL_VERSION,
        };
        let listener = Listener::bind(&address)
            .map_err(|error| Error::file("open", std::path::Path::new(&address), error))?;
        let clients = Arc::new(Clients::default());
        let shared = Arc::new(Shared {
            secret: endpoint.secret.clone(),
            clients: Arc::clone(&clients),
            options,
        });
        let accepting = task::spawn("sidecar broker", Box::pin(accept(listener, shared)));
        Ok(Self {
            endpoint,
            clients,
            accepting: Mutex::new(Some(accepting)),
        })
    }

    pub fn endpoint(&self) -> &LockEndpoint {
        &self.endpoint
    }

    /// Sends a message to every attached process.
    pub fn broadcast(&self, message: &Value) {
        if self.client_count() > 0 {
            self.clients.broadcast(&message_line(message));
        }
    }

    /// Sends the text of a message that has no keys in it. It must not have a line end.
    pub fn broadcast_line(&self, line: &str) {
        if self.client_count() > 0 {
            self.clients.broadcast(&format!("{line}\n").into());
        }
    }

    pub fn client_count(&self) -> usize {
        self.clients.lock().len()
    }

    /// Removes the socket file, for a process that ends at once.
    pub fn cleanup_sync(&self) {
        // Windows removes a pipe with its last handle.
        #[cfg(unix)]
        let _ = std::fs::remove_file(&self.endpoint.socket);
    }

    /// Ends all connections and removes the socket.
    pub fn close(&self) -> BoxFuture<'static, ()> {
        let accepting = self.stop();
        self.cleanup_sync();
        Box::pin(async move {
            if let Some(accepting) = accepting {
                let _ = accepting.await;
            }
        })
    }

    fn stop(&self) -> Option<JoinHandle<()>> {
        let accepting = self
            .accepting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(accepting) = &accepting {
            accepting.abort();
        }
        self.clients.lock().clear();
        accepting
    }
}

impl Drop for SidecarBroker {
    fn drop(&mut self) {
        if self.stop().is_some() {
            self.cleanup_sync();
        }
    }
}

impl Clients {
    fn lock(&self) -> MutexGuard<'_, Vec<Attached>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn broadcast(&self, line: &Arc<str>) {
        for attached in self.lock().iter_mut() {
            match &mut attached.held {
                Some(held) => held.push(Arc::clone(line)),
                None => attached.client.send_line(Arc::clone(line)),
            }
        }
    }

    /// Lets the broadcasts through that came during the greeting.
    fn greeted(&self, client: &BrokerClient) {
        let mut clients = self.lock();
        let attached = clients
            .iter_mut()
            .find(|known| known.client.id() == client.id());
        for line in attached
            .and_then(|attached| attached.held.take())
            .into_iter()
            .flatten()
        {
            client.send_line(line);
        }
    }
}

struct Shared {
    secret: String,
    clients: Arc<Clients>,
    options: BrokerOptions,
}

/// Dropping it ends every connection.
async fn accept(mut listener: Listener, shared: Arc<Shared>) {
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            connection = listener.accept() => match connection {
                Ok((reader, writer)) => {
                    connections.spawn(serve(Arc::clone(&shared), reader, writer));
                }
                Err(_) => tokio::time::sleep(ACCEPT_PAUSE).await,
            },
            Some(_) = connections.join_next() => {}
        }
    }
}

async fn serve(shared: Arc<Shared>, reader: Reader, writer: Writer) {
    let (queue, outgoing) = unbounded_channel();
    let client = BrokerClient::new(queue);
    let mut writing = std::pin::pin!(write_lines(writer, outgoing));
    tokio::select! {
        // The process can take nothing more.
        () = &mut writing => {}
        () = converse(&shared, &client, LineReader::new(reader)) => {
            client.close();
            let _ = timeout(LAST_WORDS, writing).await;
        }
    }
    shared
        .clients
        .lock()
        .retain(|known| known.client.id() != client.id());
}

/// Handles one process until it leaves or is refused.
async fn converse(shared: &Shared, client: &BrokerClient, mut lines: LineReader) {
    let refusal = match timeout(AUTH_TIMEOUT, lines.next()).await {
        Err(_) => Some("auth timeout"),
        Ok(Some(InputLine::Text(line))) => shared.refusal(&line),
        Ok(_) => return,
    };
    if let Some(message) = refusal {
        return client.send(&json!({ "type": "attach.error", "message": message }));
    }
    {
        let mut clients = shared.clients.lock();
        client.send(&json!({ "type": "attach.ok", "protocolVersion": BROKER_PROTOCOL_VERSION }));
        clients.push(Attached {
            client: client.clone(),
            held: Some(Vec::new()),
        });
    }
    (shared.options.on_attach)(client);
    shared.clients.greeted(client);
    loop {
        match lines.next().await {
            Some(InputLine::Text(line)) if line.trim().is_empty() => {}
            Some(InputLine::Text(line)) => (shared.options.on_line)(line, client),
            Some(InputLine::Oversize) => {
                let message = "command exceeds 4 MiB";
                return client.send(
                    &json!({ "type": "error", "code": "invalid_input", "message": message }),
                );
            }
            Some(InputLine::Tail(_)) | None => return,
        }
    }
}

impl Shared {
    /// Why the first line of a process does not let it in.
    fn refusal(&self, line: &str) -> Option<&'static str> {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return Some("invalid auth JSON");
        };
        let auth = fl_base::json::from_value::<Auth>(message)
            .ok()
            .filter(|auth| {
                auth.kind == "attach.auth"
                    && auth.protocol_version == BROKER_PROTOCOL_VERSION
                    && is_same_secret(&auth.secret, &self.secret)
            });
        auth.is_none().then_some("unauthorized")
    }
}

/// Takes the same time for every wrong secret of the right length.
fn is_same_secret(candidate: &str, expected: &str) -> bool {
    let pairs = candidate.bytes().zip(expected.bytes());
    candidate.len() == expected.len() && pairs.fold(0, |diff, (a, b)| diff | (a ^ b)) == 0
}

/// A short address that no other workspace and no earlier broker has.
fn socket_address(options: &BrokerOptions) -> Result<String> {
    let root = canonical_path(&options.cwd)?;
    let workspace = sha256_hex(root.to_string_lossy().as_bytes());
    let name = format!("flecten-{}-{}", &workspace[..16], hex(&random_bytes::<6>()));
    if cfg!(windows) {
        return Ok(format!(r"\\.\pipe\{name}"));
    }
    let runtime = env::text("XDG_RUNTIME_DIR").map(PathBuf::from);
    let runtime = runtime.filter(|path| path.as_os_str().len() <= MAX_RUNTIME_DIR && path.exists());
    let folder = runtime.unwrap_or_else(|| {
        let temporary = temp_dir();
        let fits = temporary.as_os_str().len() <= MAX_TEMP_DIR;
        if fits {
            temporary
        } else {
            PathBuf::from("/tmp")
        }
    });
    Ok(folder
        .join(format!("{name}.sock"))
        .to_string_lossy()
        .into_owned())
}
