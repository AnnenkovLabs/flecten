//! The tools that let an agent run Flecten itself: its window, chats, plans, schedules, storage,
//! settings and the rest of the product.

mod app_tool;
mod atlas;
mod cards;
mod chat;
mod command;
mod confirm;
mod connector;
mod host;
mod modules;
mod monitor;
mod peers;
mod plan;
mod product;
mod schedule;
mod storage;
mod terminal;
mod view;
mod worktree;

use std::sync::Arc;

use fl_base::Result;
use fl_ports::Tool;

pub use host::{AgentHost, AgentPorts};
pub use product::BUILTIN_SLASH;

/// All tools that run Flecten, in the order the registry lists them. Only an app with a window or a
/// command server gives them to its agents.
pub fn agent_tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    let groups = [
        modules::tools(host)?,
        cards::tools(host)?,
        schedule::tools(host)?,
        monitor::tools(host)?,
        plan::tools(host)?,
        worktree::tools(host)?,
        view::tools(host)?,
        chat::tools(host)?,
        peers::tools(host)?,
        terminal::tools(host)?,
        atlas::tools(host)?,
        connector::tools(host)?,
        storage::tools(host)?,
        product::tools(host)?,
    ];
    Ok(groups.into_iter().flatten().collect())
}
