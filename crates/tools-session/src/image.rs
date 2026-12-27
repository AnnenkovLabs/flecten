//! `generate_image`: pictures from the models the person set up.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bytes::Bytes;
use fl_base::redact::Redactor;
use fl_base::{BoxFuture, Result, utf16};
use fl_config::HarnessConfig;
use fl_events::attachment::{AttachmentReference, max_attachment_bytes};
use fl_events::media::image_dimensions;
use fl_events::{ImagePart, ToolResult};
use fl_images::{
    ContextOptions, GeneratedImage, ImageErrorKind, ImageOutcome, ImageRequest, ImageStep,
    ResolveProviderKey, generate_images, network_problem, resolve_image_service,
};
use fl_ports::{Tool, ToolContext, ToolSpec};
use fl_proto::image_generation::{
    GeneratedImagesData, GeneratedImagesKind, ImageModelConfig, ImagePreview, ImageProgress,
    SavedImage,
};
use fl_tool_util::display_path;
use serde_json::{Value, json};

use crate::image_files::{output_path, read_input, save_image};
use crate::input::{at, trim_key};
use crate::util::{self, fail};

const PREVIEW_EDGE: u32 = 768;
const PREVIEW_BYTES: usize = 300_000;
const COPY_EDGE: u32 = 2048;
/// The service's time limit counts only time without progress; this ends a job that never ends.
const JOB_CEILING: Duration = Duration::from_secs(6 * 60 * 60);

/// Downscales a PNG or JPEG: `(bytes, media type, width, height, most bytes)`. The app gives the
/// codec of the providers.
pub type ResizeImage =
    Arc<dyn Fn(&[u8], &str, u32, u32, usize) -> Option<(Vec<u8>, &'static str)> + Send + Sync>;

/// Finds the key of a provider that an image service borrows.
pub type ProviderKey = Arc<ResolveProviderKey<'static>>;

struct Shared {
    config: Arc<HarnessConfig>,
    models: Vec<ImageModelConfig>,
    provider_key: ProviderKey,
    resize: ResizeImage,
}

struct GenerateImage {
    spec: ToolSpec,
    shared: Arc<Shared>,
}

/// The models in the person's order, with their own words on when to use each.
fn model_guide(models: &[ImageModelConfig]) -> String {
    let lines: Vec<String> = models
        .iter()
        .enumerate()
        .map(|(index, model)| {
            let when = fl_base::strings::trim(&model.use_when)
                .split('\n')
                .collect::<Vec<_>>()
                .join(" ");
            let first = if index == 0 { " (default)" } else { "" };
            let when = if when.is_empty() {
                when
            } else {
                format!(": {when}")
            };
            format!("- `{}`{first}{when}", model.id)
        })
        .collect();
    format!(
        "## Models\n\nThe user set up these models and wrote when to use each. Pick the one whose description fits the request, otherwise leave model out to use the default.\n\n{}",
        lines.join("\n")
    )
}

/// The image tool for the models in Settings, or nothing when there are none.
pub fn generate_image_tool(
    config: Arc<HarnessConfig>,
    provider_key: ProviderKey,
    resize: ResizeImage,
) -> Option<Arc<dyn Tool>> {
    let models = config.images.as_ref()?.models.clone();
    if models.is_empty() {
        return None;
    }
    let mut spec = util::spec(&fl_base::schema!("tools/generate_image.json"));
    let description = fl_base::prompt!("tool-description-generate-image.md", trim);
    spec.description = format!("{description}\n\n{}", model_guide(&models));
    if let Some(Value::Object(properties)) = spec.parameters.get_mut("properties")
        && let Some(model) = properties.get_mut("model")
    {
        model["enum"] = models.iter().map(|model| model.id.clone()).collect();
    }
    let shared = Arc::new(Shared {
        config,
        models,
        provider_key,
        resize,
    });
    Some(Arc::new(GenerateImage { spec, shared }))
}

impl Tool for GenerateImage {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn refine(&self, mut args: Value) -> std::result::Result<Value, Vec<fl_ports::ArgumentIssue>> {
        trim_key(&mut args, "prompt");
        if util::text(&args, "prompt") == Some("") {
            return Err(vec![at("prompt", "Must not be empty")]);
        }
        Ok(args)
    }

    fn timeout(&self, _args: &Value, _context: &ToolContext) -> Option<Duration> {
        Some(JOB_CEILING)
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        Box::pin(run(args, context, Arc::clone(&self.shared)))
    }
}

struct Finished {
    outcome: ImageOutcome,
    target: std::path::PathBuf,
}

async fn generate(
    args: &Value,
    model: &ImageModelConfig,
    context: &ToolContext,
    shared: &Arc<Shared>,
) -> Result<Finished> {
    let paths: Vec<&str> = args
        .get("images")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mask = util::text(args, "mask");
    if mask.is_some() && paths.is_empty() {
        return Err(ImageErrorKind::Invalid
            .error("A mask marks an area of a picture: pass that picture in images."));
    }
    let service =
        resolve_image_service(&shared.config, &model.service, shared.provider_key.as_ref())?;
    // Every local problem comes up before the paid request.
    let prompt = util::text(args, "prompt").unwrap_or_default();
    let target = output_path(
        util::text(args, "path"),
        prompt,
        util::text(args, "why"),
        context,
    )
    .await?;
    let mut images = Vec::with_capacity(paths.len());
    for path in paths {
        images.push(read_input(path, context).await?);
    }
    let mask = match mask {
        Some(path) => Some(read_input(path, context).await?),
        None => None,
    };
    let text = |key| util::text(args, key).map(str::to_owned);
    let request = ImageRequest {
        prompt: prompt.to_owned(),
        model: model.model.clone(),
        count: util::int(args, "count").unwrap_or(1) as usize,
        aspect_ratio: text("aspectRatio"),
        resolution: text("resolution"),
        quality: text("quality"),
        background: text("background"),
        images,
        mask,
        extra_body: model.extra_body.clone(),
    };
    let sandbox = context.current_boundary().sandbox;
    let watched = context.clone();
    let resize = Arc::clone(&shared.resize);
    let options = ContextOptions {
        signal: context.signal.clone(),
        proxy: None,
        network_problem: Arc::new(move |url| network_problem(url, sandbox.as_deref())),
        report: Arc::new(move |step| report(step, &watched, &resize)),
    };
    let outcome = generate_images(&request, &service, options).await?;
    Ok(Finished { outcome, target })
}

/// The picture no larger than `edge` and `most` bytes, when it can be made so.
fn shrink(
    bytes: &Bytes,
    media_type: &str,
    edge: u32,
    most: usize,
    resize: &ResizeImage,
) -> Option<(Vec<u8>, &'static str)> {
    let media_type = match media_type {
        "image/png" => "image/png",
        "image/jpeg" => "image/jpeg",
        _ => return None,
    };
    let (width, height) = image_dimensions(bytes, media_type)?;
    let scale = (f64::from(edge) / f64::from(width.max(height).max(1))).min(1.0);
    if scale == 1.0 && bytes.len() <= most {
        return Some((bytes.to_vec(), media_type));
    }
    let side = |side: u32| (f64::from(side) * scale).round().max(1.0) as u32;
    resize(bytes, media_type, side(width), side(height), most)
}

fn report(step: ImageStep, context: &ToolContext, resize: &ResizeImage) {
    let Some(progress) = &context.progress else {
        return;
    };
    let preview = step.preview.as_ref().and_then(|bytes| {
        let kind = if bytes.first() == Some(&137) {
            "image/png"
        } else {
            "image/jpeg"
        };
        let (data, media_type) = shrink(bytes, kind, PREVIEW_EDGE, PREVIEW_BYTES, resize)?;
        fl_base::json::from_value::<ImagePreview>(
            json!({ "mediaType": media_type, "data": STANDARD.encode(data) }),
        )
        .ok()
    });
    progress.image(ImageProgress {
        index: step.index as u64,
        stage: step.stage,
        progress: step.progress.map(|share| share.clamp(0.0, 1.0)),
        preview,
    });
}

/// Keeps a copy with the chat, so the picture stays visible after the file moves or goes away.
async fn keep(
    image: &GeneratedImage,
    path: &str,
    context: &ToolContext,
    resize: &ResizeImage,
) -> Option<AttachmentReference> {
    let save = context.save_media.as_ref()?;
    let (data, media_type) = if image.bytes.len() as u64 <= max_attachment_bytes("image/jpeg") {
        (image.bytes.to_vec(), image.media_type)
    } else {
        shrink(
            &image.bytes,
            image.media_type,
            COPY_EDGE,
            max_attachment_bytes("image/jpeg") as usize,
            resize,
        )?
    };
    let part: ImagePart = fl_base::json::from_value(json!({
        "mediaType": media_type,
        "data": STANDARD.encode(data),
        "name": utf16::tail(path, 255),
    }))
    .ok()?;
    // The file on disk is the result. The interface reads it by path when there is no copy.
    save(vec![part]).await.ok()?.into_iter().next()
}

fn advice(kind: ImageErrorKind) -> &'static str {
    match kind {
        ImageErrorKind::Moderation => {
            "The service refused this content. Do not send the same prompt again. Tell the user what was refused, or change the part that caused it."
        }
        ImageErrorKind::Auth => {
            "The user has to fix this in Settings, Models, Images. Do not retry."
        }
        ImageErrorKind::Quota => {
            "The service is out of quota or limits requests. Do not retry right away."
        }
        ImageErrorKind::Invalid => "Change the request before trying again.",
        ImageErrorKind::Transient => {
            "One more try is reasonable. The service may have charged for this one."
        }
        ImageErrorKind::Empty => {
            "The service may have charged for this. Change the prompt before trying again."
        }
        ImageErrorKind::Timeout => {
            "The service may have charged for this. Ask the user before trying again."
        }
    }
}

fn failure(
    error: fl_base::Error,
    model: &ImageModelConfig,
    models: &[ImageModelConfig],
    context: &ToolContext,
) -> Result<ToolResult> {
    if context.signal.is_aborted() {
        return Err(error);
    }
    let message = Redactor::new(&context.secrets)
        .text(&error.message)
        .into_owned();
    let Some(kind) = ImageErrorKind::of(&error) else {
        return Ok(fail(message));
    };
    let others: Vec<String> = models
        .iter()
        .filter(|other| other.id != model.id)
        .map(|other| format!("`{}`", other.id))
        .collect();
    let alternative = if kind != ImageErrorKind::Moderation && !others.is_empty() {
        format!(" Other configured models: {}.", others.join(", "))
    } else {
        String::new()
    };
    Ok(ToolResult {
        data: Some(
            json!({ "kind": "image_error", "reason": kind.as_str(), "model": model.id, "message": message }),
        ),
        ..fail(format!("{message}\n\n{}{alternative}", advice(kind)))
    })
}

/// Some services send an empty one with every picture.
fn revised_prompt(images: &[GeneratedImage]) -> Option<String> {
    images
        .iter()
        .filter_map(|image| image.revised_prompt.as_ref())
        .find(|prompt| !prompt.is_empty())
        .cloned()
}

async fn run(args: Value, context: ToolContext, shared: Arc<Shared>) -> Result<ToolResult> {
    let asked = util::text(&args, "model");
    let Some(model) = shared
        .models
        .iter()
        .find(|model| Some(model.id.as_str()) == asked)
        .or_else(|| shared.models.first())
    else {
        return Ok(fail("No image model is set up."));
    };
    let Finished { outcome, target } = match generate(&args, model, &context, &shared).await {
        Ok(finished) => finished,
        Err(error) => return failure(error, model, &shared.models, &context),
    };

    let mut saved: Vec<SavedImage> = Vec::new();
    let mut attachments = Vec::new();
    let mut problems = outcome.notes.clone();
    for image in &outcome.images {
        let path = match save_image(Path::new(&target), image).await {
            Ok(path) => display_path(&context.cwd, &path),
            Err(error) => {
                problems.push(format!(
                    "A finished picture could not be saved: {}",
                    error.message
                ));
                continue;
            }
        };
        let size = image_dimensions(&image.bytes, image.media_type);
        let reference = keep(image, &path, &context, &shared.resize).await;
        saved.push(SavedImage {
            attachment_id: reference.as_ref().map(|reference| reference.id.clone()),
            media_type: image.media_type.to_owned(),
            bytes: image.bytes.len() as u64,
            width: size.map(|size| size.0),
            height: size.map(|size| size.1),
            path,
        });
        attachments.extend(reference);
    }
    if saved.is_empty() {
        return Ok(fail(problems.join("\n")));
    }

    let revised = revised_prompt(&outcome.images);
    let lines: Vec<String> = saved
        .iter()
        .map(|image| match (image.width, image.height) {
            (Some(width), Some(height)) => format!("- {} ({width}x{height})", image.path),
            _ => format!("- {}", image.path),
        })
        .collect();
    let output: Vec<String> = [
        format!(
            "Saved with `{}`. The user already sees the result.",
            model.id
        ),
        lines.join("\n"),
        revised.as_ref().map_or_else(String::new, |revised| {
            format!("The service rewrote the prompt: {revised}")
        }),
        problems.join("\n"),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect();
    let data = GeneratedImagesData {
        kind: GeneratedImagesKind::GeneratedImages,
        model: model.id.clone(),
        prompt: util::text(&args, "prompt").unwrap_or_default().to_owned(),
        revised_prompt: revised,
        requested: util::int(&args, "count").unwrap_or(1) as u32,
        images: saved,
    };
    Ok(ToolResult {
        data: Some(serde_json::to_value(data)?),
        // A model that cannot see gets the paths and may ask `read` to describe a picture.
        attachments: (!attachments.is_empty() && context.inspect_image.is_none())
            .then_some(attachments),
        ..ToolResult::ok(output.join("\n\n"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_rewritten_prompt_is_not_shown() {
        let image = |revised: Option<&str>| GeneratedImage {
            bytes: Bytes::from_static(b"x"),
            media_type: "image/png",
            revised_prompt: revised.map(str::to_owned),
        };
        let empty = [image(None), image(Some(""))];
        assert_eq!(revised_prompt(&empty), None);
        let late = [image(Some("")), image(Some("a calm fox"))];
        assert_eq!(revised_prompt(&late).as_deref(), Some("a calm fox"));
    }
}
