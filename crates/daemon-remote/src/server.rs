//! Server mode: a headless daemon on a VPS and the link a computer opens to it.

pub(crate) mod host;
pub(crate) mod host_projects;
pub(crate) mod hub;
pub(crate) mod hub_frames;
pub(crate) mod lines_import;
pub(crate) mod link_client;
mod link_runtime;
pub(crate) mod link_session;
pub(crate) mod link_store;
pub(crate) mod migrate;
pub(crate) mod routes;
pub(crate) mod tree_digest;
