//! The wire against real sockets, and its decisions against scripted answers.

mod attempt;
mod endings;
mod failover;
mod failover_edges;
mod failover_rules;
mod headers;
mod http;
mod lab;
mod limits;
mod server;
mod sse;
mod support;
mod transport;
