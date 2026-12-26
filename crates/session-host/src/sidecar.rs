//! A second process of the same workspace works through the first one: the first offers a socket
//! that only its user can open, and the second sends its lines there.

mod attach;
mod broker;
mod client;
mod forwarder;
mod ipc;
mod lines;

pub use attach::{Acquired, AttachedBroker, acquire_or_attach, connect_to_broker};
pub use broker::{BrokerOptions, LineListener, SidecarBroker};
pub use client::BrokerClient;
pub use forwarder::{AttachedForwarder, ForwarderOptions, RequestFailure};
pub use lines::{InputLine, LineReader};

/// Version of the messages that open a connection.
pub const BROKER_PROTOCOL_VERSION: u32 = 1;
/// The longest line in either direction, in bytes.
pub const MAX_IPC_LINE_BYTES: usize = 4 * 1024 * 1024;
