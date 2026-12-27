//! What a command needs to reach another machine: the running SSH agent and the public key of that
//! one host. Private keys and `~/.ssh` stay out of its reach.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use fl_base::fs::write_atomic;
use fl_base::hash::sha256_hex;
use fl_base::paths::{canonical_existing_path, home_dir, session_paths};
use fl_base::{Error, Result, env};
use fl_events::ToolResult;
use fl_ports::{ExecutionBoundary, ToolContext};
use fl_tool_util::prepare_scratch;
use serde_json::json;
use tokio::process::Command;

use super::record::RemoteTarget;
use crate::support::{failed_with, is_blank};

const PROBE_LIMIT: Duration = Duration::from_secs(5);
const MAX_PROBE_BYTES: usize = 512 * 1024;
const MAX_KNOWN_HOSTS_BYTES: u64 = 16 * 1024 * 1024;
const AGENT_SOCKET: &str = "SSH_AUTH_SOCK";

/// Where the SSH setup of the user is.
pub(super) struct SshHost {
    pub agent_socket: Option<PathBuf>,
    pub known_hosts: PathBuf,
    pub ssh_add: Option<PathBuf>,
    pub ssh_keygen: Option<PathBuf>,
}

impl SshHost {
    pub fn of_user() -> Self {
        Self {
            agent_socket: env::text(AGENT_SOCKET).map(PathBuf::from),
            known_hosts: home_dir().join(".ssh").join("known_hosts"),
            ssh_add: env::which("ssh-add"),
            ssh_keygen: env::which("ssh-keygen"),
        }
    }
}

/// A call that may reach the machine, and the options of its `ssh`.
pub(super) struct SshAccess {
    pub context: ToolContext,
    pub arguments: Vec<String>,
}

/// Opens the way to `target` for one call, or answers why there is none.
pub(super) async fn prepare_ssh(
    target: &RemoteTarget,
    context: &ToolContext,
    host: &SshHost,
) -> Result<std::result::Result<SshAccess, ToolResult>> {
    let refused = |refusal: Refusal| {
        let (host, port) = (&target.host, target.port);
        let data = json!({
            "kind": "remote_capability", "code": refusal.code, "host": host, "port": port,
        });
        failed_with(refusal.message, data)
    };
    match open(target, context, host).await {
        Ok(access) => Ok(Ok(access)),
        Err(refusal) => {
            context.signal.check()?;
            Ok(Err(refused(refusal)))
        }
    }
}

struct Refusal {
    code: &'static str,
    message: String,
}

impl Refusal {
    fn new(code: &'static str, message: &str) -> Self {
        Self {
            code,
            message: message.to_owned(),
        }
    }
}

impl From<Error> for Refusal {
    fn from(error: Error) -> Self {
        Self {
            code: "remote_environment_unavailable",
            message: error.message,
        }
    }
}

async fn open(
    target: &RemoteTarget,
    context: &ToolContext,
    host: &SshHost,
) -> std::result::Result<SshAccess, Refusal> {
    let socket = host.agent_socket.as_deref().and_then(live_socket).ok_or_else(|| {
        Refusal::new(
            "auth_unavailable",
            "No live SSH agent socket is available to the app. Unlock the SSH agent before submitting a remote job.",
        )
    })?;
    let (Some(add), Some(keygen)) = (&host.ssh_add, &host.ssh_keygen) else {
        return Err(Refusal::new(
            "remote_environment_unavailable",
            "SSH agent and host-key preflight tools are unavailable.",
        ));
    };
    let mut identities = Command::new(add);
    identities.arg("-l").env(AGENT_SOCKET, &socket);
    if probe(identities, context).await?.is_none() {
        return Err(Refusal::new(
            "auth_unavailable",
            "The SSH agent has no usable unlocked identities.",
        ));
    }
    let bounded = std::fs::metadata(&host.known_hosts)
        .is_ok_and(|info| info.is_file() && info.len() <= MAX_KNOWN_HOSTS_BYTES);
    if !bounded {
        return Err(Refusal::new(
            "host_key_unavailable",
            "A bounded trusted known_hosts store is required for remote execution.",
        ));
    }
    let name = match target.port {
        22 => target.host.clone(),
        port => format!("[{}]:{port}", target.host),
    };
    let mut lookup = Command::new(keygen);
    lookup.args(["-F", &name, "-f"]).arg(&host.known_hosts);
    let keys = probe(lookup, context)
        .await?
        .filter(|keys| !is_blank(Some(keys)));
    let keys = keys.ok_or_else(|| {
        Refusal::new(
            "host_key_unavailable",
            "This host and port have no trusted SSH host key. Establish host trust in your SSH client before submitting the job.",
        )
    })?;

    let mut context = context.clone();
    if context.scratch_dir.is_none() {
        let folder = fl_base::paths::scratch_root(&context.cwd).join(&*context.session_id);
        context.scratch_dir = Some(folder.into());
    }
    prepare_scratch(context.scratch_dir.as_deref())?;
    let session = session_paths(&context.cwd, context.owner_session())?.session;
    let file = format!("known-hosts-{}", &sha256_hex(name.as_bytes())[..16]);
    let known_hosts = session.join("ssh-known-hosts").join(file);
    write_atomic(
        &known_hosts,
        keys.into_bytes(),
        Some(0o600),
        &context.signal,
    )
    .await?;
    let arguments = arguments(&known_hosts);

    let mut variables = (*context.env).clone();
    variables.insert(
        AGENT_SOCKET.to_owned(),
        socket.to_string_lossy().into_owned(),
    );
    context.env = Arc::new(variables);
    let paths = [socket, known_hosts];
    let (fixed, live) = (context.boundary.clone(), context.security.take());
    context.boundary = forward(&fixed, &paths);
    // The rules can change while the job is asked about; each request sees those of its moment.
    context.security = Some(Arc::new(move || {
        let now = live.as_ref().map_or_else(|| fixed.clone(), |read| read());
        forward(&now, &paths)
    }));
    Ok(SshAccess { context, arguments })
}

/// The boundary with the agent socket and the host key open for reading.
fn forward(
    boundary: &ExecutionBoundary,
    [socket, known_hosts]: &[PathBuf; 2],
) -> ExecutionBoundary {
    let mut boundary = boundary.clone();
    if let Some(policy) = &mut boundary.os_sandbox {
        let policy = Arc::make_mut(policy);
        if !policy.env_allowlist.iter().any(|name| name == AGENT_SOCKET) {
            policy.env_allowlist.push(AGENT_SOCKET.to_owned());
        }
        // The agent is behind a closed place, which only an opened path makes visible.
        if !policy.writable_paths.contains(socket) {
            policy.writable_paths.push(socket.clone());
        }
        if !policy.read_only_paths.contains(known_hosts) {
            policy.read_only_paths.push(known_hosts.clone());
        }
    }
    boundary
}

fn arguments(known_hosts: &Path) -> Vec<String> {
    let nothing = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let no_file = if cfg!(windows) { "none" } else { "/dev/null" };
    let mut arguments = vec!["-F".to_owned(), nothing.to_owned()];
    for option in [
        "ForwardAgent=no".to_owned(),
        "StrictHostKeyChecking=yes".to_owned(),
        format!("UserKnownHostsFile={}", known_hosts.display()),
        format!("GlobalKnownHostsFile={no_file}"),
        "IdentityFile=none".to_owned(),
    ] {
        arguments.extend(["-o".to_owned(), option]);
    }
    arguments
}

/// The real path of the socket, when something can listen there.
fn live_socket(path: &Path) -> Option<PathBuf> {
    let path = canonical_existing_path(path).ok()?;
    #[cfg(unix)]
    let is_socket = {
        use std::os::unix::fs::FileTypeExt;
        std::fs::metadata(&path).ok()?.file_type().is_socket()
    };
    // The agent of Windows is a named pipe, which is no file with a type of its own.
    #[cfg(not(unix))]
    let is_socket = false;
    is_socket.then_some(path)
}

/// Standard output of a short program, or nothing when it failed or took too long.
async fn probe(mut command: Command, context: &ToolContext) -> Result<Option<String>> {
    #[cfg(windows)]
    command.creation_flags(fl_exec::HIDDEN_WINDOW);
    let output = command.stdin(Stdio::null()).kill_on_drop(true).output();
    let output = tokio::select! {
        reason = context.signal.cancelled() => return Err(reason),
        output = tokio::time::timeout(PROBE_LIMIT, output) => output,
    };
    let Ok(output) = output else {
        return Ok(None);
    };
    let output = output?;
    if output.stdout.len() > MAX_PROBE_BYTES {
        return Err(Error::invalid("SSH preflight output exceeded its limit"));
    }
    Ok(output
        .status
        .success()
        .then(|| fl_base::strings::lossy(output.stdout)))
}
