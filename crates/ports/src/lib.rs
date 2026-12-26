//! Every trait and shared handle through which one subsystem of the harness uses another.
//!
//! The lower crate takes `Arc<dyn Trait>`, the higher one implements it and the assembly injects
//! it; `docs/RUST-PORTS.md` names both sides of each port. Rules that hold for all of them:
//!
//! - An async method returns `BoxFuture`. Dropping the future stops waiting; work that must finish
//!   anyway is spawned by the implementation.
//! - A long operation takes an [`Abort`](fl_base::Abort) and ends with its reason when it fires.
//! - A subscription ends when its [`Subscription`] is dropped.
//! - Times are epoch milliseconds (`i64`) unless the type says otherwise.
//! - Listeners run on the thread of the event and must return at once.

mod agent_host;
mod app_reach;
mod atlas;
mod budget;
mod calls;
mod chats;
mod checkpoint;
mod clock;
pub mod codes;
mod command;
mod context;
mod deadline;
mod delivery;
mod diagnostic_delta;
mod diagnostics;
mod dictionary;
mod failure;
mod handle;
mod hooks;
mod host;
mod job;
mod lines;
mod lines_home;
mod logs;
mod mailbox;
mod memory;
mod model;
mod module_servers;
mod pages;
mod peers;
mod permission;
mod pool;
mod protection;
mod pulls;
mod reads;
mod refusal;
mod registry;
mod request_text;
mod run;
mod sandbox;
mod schedule;
mod selection;
mod server;
mod service_layer;
mod services;
mod session;
mod session_language;
mod session_options;
mod shell_checkpoint;
mod skill_cards;
mod speech;
mod subagent;
mod symbols;
mod table;
mod telemetry;
mod terminal;
pub mod testing;
mod text;
mod tool;
mod tool_names;
mod twin;

pub use agent_host::*;
pub use app_reach::*;
pub use atlas::*;
pub use budget::*;
pub use calls::*;
pub use chats::*;
pub use checkpoint::*;
pub use clock::*;
pub use command::*;
pub use context::*;
pub use deadline::*;
pub use delivery::*;
pub use diagnostic_delta::*;
pub use diagnostics::*;
pub use dictionary::*;
pub use failure::*;
pub use handle::*;
pub use hooks::*;
pub use host::*;
pub use job::*;
pub use lines::*;
pub use lines_home::*;
pub use logs::*;
pub use mailbox::*;
pub use memory::*;
pub use model::*;
pub use module_servers::*;
pub use pages::*;
pub use peers::*;
pub use permission::*;
pub use pool::*;
pub use protection::*;
pub use pulls::*;
pub use reads::*;
pub use refusal::*;
pub use registry::*;
pub use request_text::*;
pub use run::*;
pub use sandbox::*;
pub use schedule::*;
pub use selection::*;
pub use server::*;
pub use service_layer::*;
pub use services::*;
pub use session::*;
pub use session_language::*;
pub use session_options::*;
pub use shell_checkpoint::*;
pub use skill_cards::*;
pub use speech::*;
pub use subagent::*;
pub use symbols::*;
pub use table::*;
pub use telemetry::*;
pub use terminal::*;
pub use text::*;
pub use tool::*;
pub use tool_names::*;
pub use twin::*;
