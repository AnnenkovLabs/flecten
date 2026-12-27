//! What the browser answered, as a result for the model.

use std::path::PathBuf;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::{Result, task};
use fl_events::media::estimate_media;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_events::{ImagePart, ToolResult};
use fl_ports::ToolContext;
use fl_tool_util::prepare_scratch;
use serde_json::{Map, Value, json};

use crate::reply::BrowserReply;

pub(crate) fn web(reference: &str) -> Provenance {
    Provenance {
        source: UntrustedSource::Web,
        reference: Some(reference.to_owned()),
    }
}

pub(crate) fn failed(error: impl Into<String>) -> ToolResult {
    ToolResult {
        error: Some(error.into()),
        ..ToolResult::default()
    }
}

/// The page is data, the lines of Flecten are not. `output` stands in for the text of the page.
pub(crate) fn tool_result(reply: BrowserReply, output: Option<String>) -> ToolResult {
    let mut data = Map::new();
    if let Some(taken) = reply.taken {
        data.insert("taken".into(), json!(taken));
    }
    if let Some(handoffs) = reply.handoffs {
        data.insert("handoffs".into(), Value::Array(handoffs));
    }
    ToolResult {
        ok: reply.ok,
        output: output.unwrap_or(reply.text),
        notice: (!reply.notes.is_empty()).then(|| reply.notes.join("\n")),
        error: reply.error,
        data: (!data.is_empty()).then_some(Value::Object(data)),
        provenance: Some(web(&reply.url)),
        ..ToolResult::default()
    }
}

/// A picture of the page: described for a model without eyes, attached otherwise.
pub(crate) async fn with_picture(
    mut result: ToolResult,
    bytes: Vec<u8>,
    context: ToolContext,
) -> Result<ToolResult> {
    let image = ImagePart {
        media_type: "image/jpeg".into(),
        inline: None,
        path: None,
        data: STANDARD.encode(&bytes).into(),
        name: Some("browser-shot.jpg".into()),
        at_seconds: None,
        estimated_tokens: Some(estimate_media(&bytes, "image/jpeg")),
    };
    if let Some(inspect) = &context.inspect_image {
        let description = inspect(image, None, context.signal.clone()).await?;
        result.output = format!("{}\n\n{description}", result.output);
        return Ok(result);
    }
    let Some(save) = &context.save_media else {
        return Ok(failed("A picture needs session media storage."));
    };
    result.attachments = Some(save(vec![image]).await?);
    Ok(result)
}

/// Where the chat's browser saves downloads and whole values.
pub(crate) fn browser_folder(context: &ToolContext) -> PathBuf {
    match &context.scratch_dir {
        Some(path) => path.to_path_buf(),
        None => std::env::temp_dir()
            .join("flecten-browser")
            .join(&*context.session_id),
    }
}

/// `browser_folder`, made when it is missing.
pub(crate) async fn download_folder(context: &ToolContext) -> Result<PathBuf> {
    let path = browser_folder(context);
    let made = path.clone();
    task::blocking(
        "browser folder",
        Box::new(move || prepare_scratch(Some(&made))),
    )
    .await?;
    Ok(path)
}
