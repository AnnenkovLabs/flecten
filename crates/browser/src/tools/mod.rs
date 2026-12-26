//! Every browser tool of one runtime, each behind the same guard.

mod access;
mod approve;
mod catalog;
mod common;
mod devtools;
mod extension_words;
mod extensions;
mod history;
mod open;
mod page_text;
mod refine;
mod result;

use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result};
use fl_browser_vault::host_of_url;
use fl_events::ToolResult;
use fl_events::approval::PermissionAction;
use fl_events::tool::Provenance;
use fl_ports::{ArgumentIssue, Tool, ToolContext, ToolPermission, ToolSpec};
use fl_tool_util::resolve_tool_path;
use serde_json::Value;

use catalog::Definition;
use result::{browser_folder, failed, web, with_picture};

use crate::calls::Alive;
use crate::guard::{GuardedCall, HOLD_ALLOWANCE, ShowPicture};
use crate::service::BrowserService;

/// What the tools work with.
pub(crate) struct Parts {
    pub service: Arc<BrowserService>,
    /// The `write` tool, which saves the body of a response under its usual checks.
    pub write: Arc<dyn Tool>,
    /// Names of all browser tools in their order.
    pub names: Vec<String>,
}

struct BrowserTool {
    definition: Definition,
    parts: Arc<Parts>,
}

/// The tools of both modes; `write` is the tool that writes files of the project.
pub fn browser_tools(
    service: &Arc<BrowserService>,
    write: Arc<dyn Tool>,
) -> Result<Vec<Arc<dyn Tool>>> {
    let definitions = catalog::definitions()?;
    let names = definitions.iter().map(|tool| tool.spec.name.clone());
    let parts = Arc::new(Parts {
        service: Arc::clone(service),
        write,
        names: names.collect(),
    });
    let tools = definitions.into_iter().map(|definition| {
        Arc::new(BrowserTool {
            definition,
            parts: Arc::clone(&parts),
        }) as Arc<dyn Tool>
    });
    Ok(tools.collect())
}

fn show(context: &ToolContext) -> ShowPicture {
    let context = context.clone();
    Arc::new(move |result: ToolResult, bytes| {
        // Without a way to hand the picture over, the words and the marked elements still arrive.
        if context.inspect_image.is_none() && context.save_media.is_none() {
            return Box::pin(async move { Ok(result) });
        }
        Box::pin(with_picture(result, bytes, context.clone()))
    })
}

pub(crate) fn alive(context: &ToolContext) -> Alive {
    let progress = context.progress.clone();
    Arc::new(move || {
        if let Some(progress) = &progress {
            progress.alive();
        }
    })
}

impl Tool for BrowserTool {
    fn spec(&self) -> &ToolSpec {
        &self.definition.spec
    }

    fn refine(&self, args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        let issues = (self.definition.refine)(&args);
        if issues.is_empty() {
            Ok(args)
        } else {
            Err(issues)
        }
    }

    fn permission(&self, args: &Value) -> ToolPermission {
        let free = match self.definition.spec.name.as_str() {
            "browser_close" | "browser_history" => true,
            "browser_tabs" => args.get("operation").is_some_and(|name| name == "list"),
            _ => false,
        };
        if free {
            return ToolPermission::Free;
        }
        let writes = self.definition.spec.name == "browser_network" && args.get("saveTo").is_some();
        ToolPermission::Action(if writes {
            PermissionAction::Write
        } else {
            PermissionAction::Network
        })
    }

    fn timeout(&self, _args: &Value, _context: &ToolContext) -> Option<Duration> {
        // A call may first wait for the person to give control back.
        Some(self.definition.limit + HOLD_ALLOWANCE)
    }

    fn provenance(&self, _args: &Value) -> Option<Provenance> {
        self.definition.source.map(web)
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let save_to = args.get("saveTo").and_then(Value::as_str);
        let call = GuardedCall {
            session_id: context.session_id.to_string(),
            tool: self.definition.spec.name.clone(),
            signal: context.signal.clone(),
            alive: alive(&context),
            folder: browser_folder(&context),
            save_to: save_to.map(|path| resolve_tool_path(&context.cwd, path)),
            show: show(&context),
            args: args.clone(),
        };
        let (parts, run) = (Arc::clone(&self.parts), self.definition.run);
        let work = move |signal: Abort| -> BoxFuture<'static, Result<ToolResult>> {
            Box::pin(async move {
                let context = ToolContext { signal, ..context };
                // Placeholders of the person's values become the values only now, on the way to
                // the page.
                let view = parts.service.view(&context.session_id);
                let host = view.and_then(|view| host_of_url(&view.url?));
                let filled = parts.service.privacy.fill(args, host.as_deref()).await?;
                // An error can repeat an argument, so it is cleaned like any other result.
                Ok(run(Arc::clone(&parts), filled, context)
                    .await
                    .unwrap_or_else(|error| failed(error.message)))
            })
        };
        self.parts.service.guarded(call, Box::new(work))
    }
}
