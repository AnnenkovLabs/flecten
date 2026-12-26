//! `atlas`: the shared notes and boards of the project.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_ports::{ArgumentIssue, AtlasAccess, Tool, ToolContext, ToolSpec};
use serde_json::Value;

use crate::input::{at, issue};
use crate::util;

pub fn atlas_tool(atlas: Arc<dyn AtlasAccess>) -> Arc<dyn Tool> {
    let spec = util::spec(&fl_base::schema!("tools/atlas.json"));
    Arc::new(Atlas { spec, atlas })
}

struct Atlas {
    spec: ToolSpec,
    atlas: Arc<dyn AtlasAccess>,
}

/// The fields of each operation: those it needs and those it may have. Others are dropped.
fn fields(operation: &str) -> Option<(&'static [&'static str], &'static [&'static str])> {
    Some(match operation {
        "list" => (&[], &[]),
        "read" => (&["path"], &["space"]),
        "search" => (&["query"], &["space", "limit"]),
        "write" => (&["path", "text", "summary"], &["space"]),
        "card" => (
            &["board"],
            &[
                "space",
                "id",
                "title",
                "status",
                "description",
                "priority",
                "milestone",
            ],
        ),
        _ => return None,
    })
}

impl Tool for Atlas {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn refine(&self, mut args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        let operation = util::text(&args, "operation")
            .unwrap_or_default()
            .to_owned();
        let Some((needed, allowed)) = fields(&operation) else {
            return Err(vec![at("operation", "Invalid option")]);
        };
        let Some(object) = args.as_object_mut() else {
            return Err(vec![issue(Vec::new(), "Expected an object")]);
        };
        let missing: Vec<ArgumentIssue> = needed
            .iter()
            .filter(|field| !object.contains_key(**field))
            .map(|field| at(field, format!("{field} is required for {operation}")))
            .collect();
        if !missing.is_empty() {
            return Err(missing);
        }
        object.retain(|key, _| {
            key == "operation" || needed.contains(&key.as_str()) || allowed.contains(&key.as_str())
        });
        Ok(args)
    }

    fn timeout(&self, _args: &Value, _context: &ToolContext) -> Option<Duration> {
        Some(Duration::from_secs(60))
    }

    fn provenance(&self, args: &Value) -> Option<Provenance> {
        let named = util::text(args, "path").or_else(|| util::text(args, "board"));
        Some(Provenance {
            source: UntrustedSource::File,
            reference: Some(named.unwrap_or("Atlas").to_owned()),
        })
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let run = self
            .atlas
            .execute(args, context.owner_session(), context.signal.clone());
        Box::pin(async move { Ok(ToolResult::ok(run.await?)) })
    }
}
