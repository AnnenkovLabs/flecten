//! The order of the tools in a request.

use fl_base::strings::locale_compare;
use fl_events::provider::ToolSchema;

/// A tool as one request sends it.
#[derive(Clone, Copy)]
pub(crate) struct SentTool<'a> {
    pub schema: &'a ToolSchema,
    /// The provider keeps it out of the prompt until it is loaded.
    pub deferred: bool,
}

impl<'a> From<&'a ToolSchema> for SentTool<'a> {
    fn from(schema: &'a ToolSchema) -> Self {
        let deferred = schema.defer_loading == Some(true);
        Self { schema, deferred }
    }
}

/// The tools that never change first, then the ones of MCP servers and the deferred ones by name,
/// so that a new tool leaves the cached prefix whole. The number is the tool to end a cache at.
pub(crate) fn order_tools(tools: Vec<SentTool<'_>>) -> (Vec<SentTool<'_>>, Option<usize>) {
    let (mut dynamic, mut ordered): (Vec<_>, Vec<_>) = tools
        .into_iter()
        .partition(|tool| tool.deferred || tool.schema.name.starts_with("mcp_"));
    dynamic.sort_by(|a, b| locale_compare(&a.schema.name, &b.schema.name));
    let fixed = ordered.len();
    ordered.append(&mut dynamic);
    let last = if fixed > 0 { fixed } else { ordered.len() };
    (ordered, last.checked_sub(1))
}

/// The tools of a protocol that knows no deferred ones, in their order.
pub(crate) fn ordered(tools: &[ToolSchema]) -> (Vec<SentTool<'_>>, Option<usize>) {
    order_tools(tools.iter().map(SentTool::from).collect())
}
