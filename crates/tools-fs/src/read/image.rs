//! An image: described by a vision model, or attached for the model to see.

use std::path::Path;

use fl_base::{Result, task};
use fl_events::ToolResult;
use fl_events::image::read_image;
use fl_ports::ToolContext;
use serde_json::json;

use crate::support::{failed, succeeded};

pub(super) async fn read(
    path: &Path,
    focus: Option<String>,
    context: &ToolContext,
) -> Result<ToolResult> {
    let owned = path.to_owned();
    let image = task::blocking("read image", Box::new(move || read_image(&owned))).await?;
    let data = json!({ "kind": "read", "path": path, "mediaType": image.media_type });
    if let Some(inspect) = &context.inspect_image {
        let description = inspect(image, focus, context.signal.clone()).await?;
        return Ok(succeeded(
            format!("Image: {}\n\n{description}", path.display()),
            data,
        ));
    }
    let Some(save) = &context.save_media else {
        return Ok(failed("Image reading requires session media storage."));
    };
    let attachments = save(vec![image]).await?;
    let mut result = succeeded(format!("Image: {}", path.display()), data);
    result.attachments = Some(attachments);
    Ok(result)
}
