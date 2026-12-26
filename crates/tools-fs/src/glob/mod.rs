//! The `glob` tool.

mod gitignore;
mod pattern;
mod results;
mod run;

use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_ports::{Tool, ToolContext, ToolSpec};
use serde::Deserialize;
use serde_json::Value;

pub(crate) use gitignore::Ignores;

use crate::support::{arguments, spec};

#[derive(Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    Entries,
    #[default]
    Files,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Sort {
    Mtime,
    Path,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GlobArgs {
    #[serde(default = "everything")]
    pub pattern: String,
    #[serde(default)]
    pub mode: Option<Mode>,
    #[serde(default)]
    pub include_generated: bool,
    #[serde(default)]
    pub offset: Option<usize>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub sort: Option<Sort>,
    #[serde(default)]
    pub max_results: Option<usize>,
}

fn everything() -> String {
    "*".into()
}

struct Glob(ToolSpec);

impl Tool for Glob {
    fn spec(&self) -> &ToolSpec {
        &self.0
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        Box::pin(async move { run::run(arguments(args)?, context).await })
    }
}

/// Finds files and folders by name.
pub fn glob_tool() -> Arc<dyn Tool> {
    Arc::new(Glob(spec(&fl_base::schema!("tools/glob.json"))))
}
