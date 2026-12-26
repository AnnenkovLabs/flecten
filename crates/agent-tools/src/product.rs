//! What the agent knows and does about Flecten itself.

mod app_info;
mod models;
mod other;
mod review;
mod status;
mod twin;

use std::sync::Arc;

use fl_base::Result;
use fl_ports::Tool;

use crate::host::AgentHost;

pub use other::BUILTIN_SLASH;

pub(crate) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    let mut tools = status::tools(host)?;
    tools.extend(models::tools(host)?);
    tools.extend(review::tools(host)?);
    tools.extend(twin::tools(host)?);
    tools.extend(other::tools(host)?);
    Ok(tools)
}
