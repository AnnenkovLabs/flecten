//! Local recordings, probed first and decoded only for the requested interval.
use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::media::recording_type;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_ports::{Tool, ToolContext, ToolSpec};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

use crate::support::{arguments, failed, spec, succeeded};

mod ffmpeg;
mod fragment;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Args {
    path: String,
    start_seconds: Option<f64>,
    end_seconds: Option<f64>,
    frames_per_second: Option<f64>,
    modalities: Option<Vec<Mode>>,
    width: Option<u32>,
    height: Option<u32>,
    crop: Option<Crop>,
}

impl Args {
    fn wants(&self, mode: Mode) -> bool {
        self.modalities.as_ref().is_none_or(|m| m.contains(&mode))
    }
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Frames,
    Audio,
}
#[derive(Deserialize)]
struct Crop {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

struct MediaRead(ToolSpec);

impl Tool for MediaRead {
    fn spec(&self) -> &ToolSpec {
        &self.0
    }

    fn provenance(&self, args: &Value) -> Option<Provenance> {
        Some(Provenance {
            source: UntrustedSource::File,
            reference: args.get("path").and_then(Value::as_str).map(str::to_owned),
        })
    }

    fn timeout(&self, _: &Value, _: &ToolContext) -> Option<std::time::Duration> {
        Some(std::time::Duration::from_secs(180))
    }
    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        Box::pin(async move { run(arguments(args)?, context).await })
    }
}

pub fn media_read_tool() -> Arc<dyn Tool> {
    Arc::new(MediaRead(spec(&fl_base::schema!("tools/media_read.json"))))
}

pub(crate) async fn metadata(path: PathBuf, context: ToolContext) -> Result<ToolResult> {
    run(
        Args {
            path: path.to_string_lossy().into_owned(),
            ..Args::default()
        },
        context,
    )
    .await
}

async fn run(args: Args, context: ToolContext) -> Result<ToolResult> {
    let path = fl_tool_util::resolve_tool_path(&context.cwd, &args.path);
    if !path.is_file() {
        return Ok(failed(format!("File not found: {}", args.path)));
    }
    let info = match ffmpeg::probe(&path, &context).await {
        Ok(info) => info,
        Err(error) => return Ok(failed(error.message)),
    };
    // The file's own words are untrusted, so this goes beside them and not into the output.
    let unheard = info.has_audio && args.wants(Mode::Audio) && !fragment::hears(&context);
    let notice = unheard.then(|| fl_base::prompt!("media-no-hearing.md", trim).into_owned());
    let media_type = recording_type(&path);
    let mut data = serde_json::to_value(&info.facts)?;
    data["kind"] = "media".into();
    data["path"] = json!(path);
    data["mediaType"] = json!(media_type);
    let title = if info.width.is_some() {
        "Video"
    } else {
        "Audio"
    };
    let mut lines = vec![format!("{title}: {}", path.display())];
    if args.start_seconds.is_none() && args.end_seconds.is_none() {
        lines.push(format!("Duration: {} s", info.duration_seconds));
        if let (Some(w), Some(h)) = (info.width, info.height) {
            lines.push(format!("Frame size: {w}x{h}"));
        }
        if let Some(rate) = info.source_fps {
            lines.push(format!("Frame rate: {rate}"));
        }
        lines.push(format!(
            "Sound: {}",
            if info.has_audio { "yes" } else { "no" }
        ));
        lines.push(
            "Call media_read again with startSeconds and endSeconds to see or hear a fragment."
                .into(),
        );
        let mut result = succeeded(lines.join("\n"), data);
        result.notice = notice;
        return Ok(result);
    }
    let result = match fragment::extract(&path, args, info, &context, &mut lines, &mut data).await {
        Ok(parts) => {
            let mut result = succeeded(lines.join("\n"), data);
            result.notice = notice;
            if !parts.is_empty() {
                let Some(save) = context.save_media else {
                    return Ok(failed("Media reading requires session media storage."));
                };
                result.attachments = Some(save(parts).await?);
            }
            result
        }
        Err(error) => failed(error.message),
    };

    Ok(result)
}
