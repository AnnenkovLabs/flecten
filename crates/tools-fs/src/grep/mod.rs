//! The `grep` tool.

mod block;
mod expand;
mod file;
mod noise;
mod output;
mod pattern;
mod rank;
mod related;
mod render;
mod run;
mod tree;

use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_ports::{Tool, ToolContext, ToolSpec};
use serde::Deserialize;
use serde_json::Value;

use crate::support::{arguments, spec};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GrepArgs {
    pub pattern: String,
    #[serde(default)]
    pub literal: bool,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub glob: Option<String>,
    #[serde(default, rename = "type")]
    pub file_type: Option<String>,
    #[serde(default)]
    pub case_sensitive: Option<bool>,
    #[serde(default)]
    pub multiline: bool,
    #[serde(default)]
    pub context: Option<usize>,
    #[serde(default)]
    pub before_context: Option<usize>,
    #[serde(default)]
    pub after_context: Option<usize>,
    #[serde(default)]
    pub offset: Option<usize>,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub count: bool,
    #[serde(default)]
    pub files_with_matches: bool,
    #[serde(default)]
    pub max_results: Option<usize>,
}

struct Grep(ToolSpec);

impl Tool for Grep {
    fn spec(&self) -> &ToolSpec {
        &self.0
    }

    fn provenance(&self, args: &Value) -> Option<Provenance> {
        let path = args.get("path").and_then(Value::as_str).unwrap_or(".");
        Some(Provenance {
            source: UntrustedSource::File,
            reference: Some(path.to_owned()),
        })
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        Box::pin(async move { run::run(arguments(args)?, context).await })
    }
}

/// Searches the contents of files.
pub fn grep_tool() -> Arc<dyn Tool> {
    Arc::new(Grep(spec(&fl_base::schema!("tools/grep.json"))))
}
