//! The gateway of `flectend`: workspaces with their runtimes, and the HTTP, SSE and WebSocket
//! surface that serves them.
//!
//! It holds no harness logic. A [`Workspace`] supervises one runtime and moves JSON lines between it
//! and the streams attached to it; the lines are embedded in frames as the runtime wrote them. What
//! only the whole daemon knows (Flamewake, added computers, remote control, the server link) comes in
//! through the closures and traits of [`GatewayContext`], [`RegistryOptions`] and [`LinesWorkspace`].

mod auth;
mod client;
mod command_check;
mod daemon_link;
mod event_reader;
mod event_ring;
mod folder;
mod http;
mod lines_workspace;
mod outbox;
mod problem;
mod request;
mod restart_policy;
mod runtime_process;
mod schema;
mod server;
mod socket;
mod sse;
mod timer;
mod web_socket;
pub mod wire;
mod workspace;
mod workspace_action;
mod workspaces;

pub use auth::{RequestGuard, create_token};
pub use client::{DaemonClient, RemoteComputer};
pub use command_check::{CommandIssue, MAX_COMMAND_BYTES, command_timeout, wire_command};
pub use daemon_link::{LocatedDaemon, ProfileDaemon, locate_daemon};
pub use event_reader::{EventReader, StreamEvent};
pub use event_ring::{DEFAULT_RING_LIMITS, EventRing, RingEntry, RingLimits};
pub use folder::workspace_id;
pub use http::{ComputerRoutes, GatewayContext, Routes, fetch_handler};
pub use lines_workspace::{LinesWorkspace, empty_lines_state};
pub use problem::{
    HTTP_ERROR, INVALID_REPLY, PROTOCOL_MISMATCH, ProblemCode, Refused, json, problem, problem_of,
    raw_json, refuse, refuse_because, refused,
};
pub use request::{allow, body, client_gone, header, not_found, path, query};
pub use restart_policy::RestartPolicy;
pub use runtime_process::{
    MAX_RUNTIME_LINE_CHARS, RuntimeHandlers, RuntimeProcess, RuntimeSpawner, RuntimeSpawnerOptions,
    create_runtime_spawner, runtime_command, set_runtime_program,
};
pub use schema::{
    Capabilities, DaemonHello, Limits, OpenWorkspace, Problem, Retention, WorkspaceInfo,
    WorkspaceList, WorkspaceReply, WorkspaceState,
};
pub use server::{FetchHandler, Server, serve};
pub use sse::SSE_HEARTBEAT;
pub use timer::Timer;
pub use web_socket::{
    OpenSocket, Socket, SocketHandler, upgrade, upgrade_limited, upgrade_required,
};
pub use workspace::{
    Attachment, DaemonCommands, Log, Observe, RESUME_GRACE, Resumption, Stream, Workspace,
    WorkspaceOptions, WorkspaceSink,
};
pub use workspace_action::{
    Connect, DeviceConnection, RemoteStream, WorkspaceContext, workspace_action,
};
pub use workspaces::{ComputerRuntimes, RegistryOptions, ServerRuntimes, WorkspaceRegistry};
