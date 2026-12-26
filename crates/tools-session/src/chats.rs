//! `chats`: a chat starts others on models of its choice and leads them.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{BoxFuture, Result};
use fl_config::{HarnessConfig, model_notes_text};
use fl_events::ToolResult;
use fl_ports::{ArgumentIssue, LedChats, SANDBOX_WAIT, Tool, ToolContext, ToolSpec};
use fl_proto::Validate;
use fl_proto_services::chats::ChatsArgs;
use serde_json::Value;

use crate::input::{issue, strip_unknown};
use crate::util::{self, fail};

const MINUTE: Duration = Duration::from_secs(60);
const LONG: Duration = Duration::from_secs(12 * 60);

/// The description ends with the notes on the models this chat can use.
pub fn chats_tool(chats: Arc<dyn LedChats>, config: &HarnessConfig) -> Arc<dyn Tool> {
    let mut spec = util::spec(&fl_base::schema!("tools/chats.json"));
    let description = fl_base::prompt!("tool-description-chats.md", trim);
    spec.description = format!("{description}\n\n{}", model_notes_text(config));
    Arc::new(Chats { spec, chats })
}

struct Chats {
    spec: ToolSpec,
    chats: Arc<dyn LedChats>,
}

fn parse(args: Value) -> fl_base::Result<ChatsArgs> {
    let mut parsed: ChatsArgs = fl_base::json::read(args)?;
    parsed.validate("")?;
    Ok(parsed)
}

impl Tool for Chats {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn refine(&self, mut args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        strip_unknown(&Value::Object((*self.spec.parameters).clone()), &mut args);
        match parse(args).and_then(|parsed| Ok(serde_json::to_value(parsed)?)) {
            Ok(args) => Ok(args),
            Err(error) => Err(vec![issue(Vec::new(), error.message)]),
        }
    }

    /// A start may carry code to another computer and then wait for a sandbox there; an apply has
    /// it packed there and carried back.
    fn timeout(&self, args: &Value, _context: &ToolContext) -> Option<Duration> {
        Some(match util::text(args, "operation") {
            Some("start") => LONG + SANDBOX_WAIT + 2 * MINUTE + MINUTE,
            Some("apply") => 2 * LONG + MINUTE,
            _ => 2 * MINUTE,
        })
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        match parse(args) {
            Ok(args) => {
                let run = self
                    .chats
                    .execute(context.owner_session(), args, context.signal.clone());
                Box::pin(async move { Ok(run.await) })
            }
            Err(error) => util::done(fail(error.message)),
        }
    }
}
