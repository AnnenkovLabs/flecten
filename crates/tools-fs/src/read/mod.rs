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

use std::path::Path;
use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_ports::{Tool, ToolContext, ToolSpec};
use fl_tool_util::{SearchContext, can_read_search_path};
use serde::Deserialize;
use serde_json::Value;

use crate::support::{arguments, failed, spec};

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

/// Refuses a change that shows no knowledge of what it replaces, and hands the model the file at
/// once, which counts as a read. `error` says why nothing was changed.
pub(crate) async fn refuse_unseen(
    path: &Path,
    error: String,
    context: &ToolContext,
) -> Result<ToolResult> {
    let refused = failed(format!("{error} Read it first."));
    if !can_read_search_path(&SearchContext::from(context), path, "read").await {
        return Ok(refused);
    }
    let whole = ReadArgs {
        path: path.to_string_lossy().into_owned(),
        focus: None,
        pages: None,
        offset: None,
        character_offset: None,
        limit: None,
    };
    let shown = run::run(whole, context.clone()).await?;
    // A picture or a binary file does not count as read.
    if !shown.ok || !context.reads.was_read(&path.to_string_lossy()) {
        return Ok(refused);
    }
    Ok(ToolResult {
        ok: false,
        error: Some(format!(
            "{error} Its current contents follow; repeat the call if it is still right for them."
        )),
        data: None,
        ..shown
    })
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
