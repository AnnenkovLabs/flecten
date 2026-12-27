//! Other computers: the ones added here (their connections, folders, ports, moves and led chats)
//! and what this computer serves to a computer that added it.

mod adding;
mod commands;
mod computers;
mod connection;
mod dial;
mod folders;
mod forwards;
mod heartbeat;
mod http;
mod led;
mod led_delivery;
mod led_store;
mod led_wire;
mod link;
mod load;
mod models;
mod move_files;
mod move_host;
mod move_peer;
mod move_run;
mod move_store;
mod moves;
mod pairing;
mod port_list;
mod port_pipe;
mod ports;
mod presence;
mod projects;
mod proof;
mod proxy;
mod reach;
mod routes;
mod runtime;
mod session;
mod socket;
mod ssh;
mod ssh_config;
mod store;
mod util;
mod waits;
mod wake;

pub use computers::{Computers, ComputersOptions};
pub use connection::Connection;
pub use dial::dial;
pub use folders::folders;
pub use load::{LoadWatch, watch_load};
pub use models::{ModelList, profile_models};
pub use move_files::CHUNK;
pub use move_peer::{CloseFolder, MovesRoute, moves_route};
pub use pairing::{PEER_TIMEOUT, pair_code};
pub use port_list::{ListeningPort, listening};
pub use ports::{PortsContext, ports_route};
pub use presence::{Presence, PresenceOptions};
pub use projects::{local_projects, peer_projects};
pub use proof::{ProofDevice, ProofRequest, Prover, proves};
pub use routes::{Kind, Network, way_kind};
pub use ssh::{SshEnv, SshReady, SshRequest, SshTunnel, open_tunnel, prepare_ssh};
pub use ssh_config::ssh_hosts;
pub use waits::WorkspaceWaits;
pub use wake::{Sender, hardware_addresses, ipv4_addresses};

#[cfg(test)]
mod tests;
