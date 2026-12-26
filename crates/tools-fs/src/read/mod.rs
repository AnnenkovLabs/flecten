//! The `read` tool.

mod decode;
mod directory;
mod image;
mod line_slice;
mod notebook;
mod numbered;
mod pdf;
mod run;
mod suggest;
mod text;
mod window;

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
pub(crate) struct ReadArgs {
    pub path: String,
    #[serde(default)]
    pub focus: Option<String>,
    #[serde(default)]
    pub pages: Option<String>,
    #[serde(default)]
    pub offset: Option<i64>,
    #[serde(default)]
    pub character_offset: Option<usize>,
    #[serde(default)]
    pub limit: Option<usize>,
}

struct Read(ToolSpec);

impl Tool for Read {
    fn spec(&self) -> &ToolSpec {
        &self.0
    }

    fn provenance(&self, args: &Value) -> Option<Provenance> {
        Some(Provenance {
            source: UntrustedSource::File,
            reference: args.get("path").and_then(Value::as_str).map(str::to_owned),
        })
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        Box::pin(async move { run::run(arguments(args)?, context).await })
    }
}

/// Reads files, folders, notebooks, PDFs and images. `image_focus` offers the question about an
/// image, for a model that reads images only through a vision model.
pub fn read_tool(image_focus: bool) -> Arc<dyn Tool> {
    let text = if image_focus {
        fl_base::schema!("tools/read.text-only-model.json")
    } else {
        fl_base::schema!("tools/read.json")
    };
    Arc::new(Read(spec(&text)))
}
