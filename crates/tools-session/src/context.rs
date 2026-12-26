//! `context`: the pages of the running conversation.

use std::sync::Arc;

use fl_base::strings::trim;
use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::page_command::PageCommand;
use fl_ports::{ArgumentIssue, InputSchema, PageAccess, Tool, ToolContext, ToolSpec};
use fl_tool_util::{SearchContext, can_read_search_path};
use serde_json::Value;

use crate::input::refused;
use crate::util::{self, fail};

pub fn context_tool() -> Arc<dyn Tool> {
    Arc::new(Context(util::spec(&fl_base::schema!("tools/context.json"))))
}

struct Context(ToolSpec);

/// Trims every text but `query`, where a space can be searched for.
fn trim_texts(args: &mut Value) {
    let fields = args.as_object_mut().into_iter().flatten();
    for (_, field) in fields.filter(|(name, _)| *name != "query") {
        let texts = match field {
            Value::Array(items) => items.iter_mut(),
            text => std::slice::from_mut(text).iter_mut(),
        };
        for text in texts {
            if let Value::String(text) = text {
                *text = trim(text).to_owned();
            }
        }
    }
}

impl Tool for Context {
    fn spec(&self) -> &ToolSpec {
        &self.0
    }

    fn input_schema(&self) -> InputSchema<'_> {
        InputSchema::Unchecked
    }

    /// The nulls go and a forgotten `op` is filled in, so that everyone reads the same command.
    fn refine(&self, mut args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        if let Value::Object(fields) = &mut args {
            fields.retain(|_, field| !field.is_null());
            let bare = fields.get("summary").is_some_and(Value::is_string)
                || fields.keys().all(|key| key == "focus" || key == "title");
            if !fields.contains_key("op") && bare {
                fields.insert("op".into(), "compact".into());
            }
        }
        match PageCommand::parse(args.clone()) {
            Ok(_) => {
                trim_texts(&mut args);
                Ok(args)
            }
            Err(error) => Err(refused(&self.0.parameters, "op", &args, error)),
        }
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let Some(pages) = context.context_pages.clone() else {
            return util::done(fail(
                "Logical page control is unavailable in this execution scope.",
            ));
        };
        let access: PageAccess = Arc::new(move |path| {
            let context = context.clone();
            Box::pin(async move {
                can_read_search_path(&SearchContext::from(&context), &path, "context").await
            })
        });
        Box::pin(async move { Ok(pages.execute(args, access).await) })
    }
}
