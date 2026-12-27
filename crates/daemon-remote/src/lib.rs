//! Remote control of `flectend` (the listener for paired devices, tunnels, notifications) and
//! server mode (the link between a computer and a server, both of its ends).

mod appimage;
mod approvals;
mod awake;
mod away;
mod background;
mod cloudflared;
mod control;
mod devices;
mod events;
mod files;
mod github;
mod http;
mod listener;
mod listener_api;
mod listener_computer;
mod listener_workspaces;
mod media;
mod notifications;
mod protocols;
mod routes;
mod server;
mod share;
mod storage;
mod tailscale;
mod tunnel_record;
mod turn;
mod web_push;

pub use awake::SystemAwake;
pub use background::retire_orphaned_service;
pub use control::{RemoteControl, RemoteOptions};
pub use github::GitHubHook;
pub use server::host::{ServerHost, ServerHostOptions, server_name};
pub use server::hub::{HubHooks, LinkHub};
pub use server::link_client::{LinkClient, LinkClientOptions};
pub use server::migrate::{MigrateSend, migrate_lines};
pub use server::routes::{LinkRoutes, ServerRoutesOptions, server_routes};

#[cfg(test)]
mod tests;
