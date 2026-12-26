//! What modules and skills add to a session.

use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Result};
use fl_events::hooks::HookDefinitions;
use fl_events::module_surface::{ModuleDelivery, ModuleSurfaceInput};
use fl_events::{Message, ToolResult};
use fl_proto::skills::SkillReference;

use crate::{Services, ToolContext};

/// The modules of a workspace as a session uses them.
pub trait ModuleSessionPort: Send + Sync {
    /// Whether any module is installed. Without one the `module` tool stays out of the request.
    fn has_modules(&self) -> bool {
        true
    }

    /// Lets the sessions of one conversation use the same module instances. Each keeps its own
    /// tool rights.
    fn share_session<'a>(
        &'a self,
        owner: &'a str,
        participant: &'a str,
    ) -> BoxFuture<'a, Result<()>>;

    /// The services of a session, or of the workspace without one.
    fn services(&self, session_id: Option<&str>) -> Arc<dyn Services>;

    /// Loads what the session needs before a run.
    fn prepare<'a>(
        &'a self,
        session_id: &'a str,
        history: &'a [Message],
        signal: Abort,
    ) -> BoxFuture<'a, Result<()>>;

    /// Text for the model before its next turn.
    fn before_turn<'a>(
        &'a self,
        session_id: &'a str,
        history: &'a [Message],
        signal: Abort,
    ) -> BoxFuture<'a, Result<Option<ModuleDelivery>>>;

    /// Hooks the modules bring.
    fn hooks(&self, session_id: &str) -> HookDefinitions;

    /// Runs a tool from the surface of a module, with the rights of the session.
    fn invoke_surface(
        &self,
        input: ModuleSurfaceInput,
        context: ToolContext,
    ) -> BoxFuture<'static, Result<ToolResult>>;

    fn close<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<()>>;
}

/// Skills chosen in the background that became ready.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkillDelivery {
    pub text: String,
    pub references: Vec<SkillReference>,
}

/// The skills of a workspace as a session uses them.
pub trait SkillSessionPort: Send + Sync {
    /// Skills that are ready, within a budget of tokens. Never waits for a choice in progress.
    fn before_turn<'a>(
        &'a self,
        session_id: &'a str,
        history: &'a [Message],
        max_tokens: usize,
    ) -> BoxFuture<'a, Result<Option<SkillDelivery>>>;
}
