//! Decode the chosen frames and sound into temporary files.

use fl_base::{Error, Result};
use fl_events::ImagePart;
use fl_events::image::{base64, read_image};
use fl_ports::ToolContext;
use serde_json::{Value, json};
use std::path::Path;

use super::ffmpeg::{Folder, Info};
use super::{Args, Mode, ffmpeg};

struct Range {
    start: f64,
    end: f64,
    fps: f64,
    times: Vec<f64>,
    sound: bool,
}
impl Range {
    fn new(args: &Args, info: &Info, native: bool, hears: bool) -> Result<Self> {
        let duration = info.duration_seconds;
        let start = args.start_seconds.unwrap_or_default().clamp(0., duration);
        let end = args.end_seconds.unwrap_or(duration).min(duration);
        if end <= start {
            return Err(Error::invalid(format!(
                "The fragment is empty: the recording ends at {duration} s."
            )));
        }
        let length = end - start;
        let fps = args.frames_per_second.unwrap_or((12. / length).min(2.));
        if !(fps > 0. && fps <= 30.) {
            return Err(Error::invalid(
                "framesPerSecond must be positive and at most 30.",
            ));
        }
        let sound = info.has_audio && args.wants(Mode::Audio);
        if sound && hears && length > 600. {
            return Err(Error::invalid("Sound fragments can be at most 600 s long."));
        }
        let mut times = Vec::new();
        if info.stream.is_some() && args.wants(Mode::Frames) {
            let max = if native {
                fl_events::attachment::MAX_VIDEO_FILES - 1
            } else {
                32
            };
            let estimate = (length * fps).ceil() as usize;
            let count = if args.frames_per_second.is_none() {
                estimate.min(12)
            } else {
                estimate
            };
            if count > max {
                return Err(Error::invalid(format!(
                    "You requested {count} frames. The limit is {max}. Use a shorter fragment or fewer frames per second."
                )));
            }
            times = (0..count)
                .map(|i| start + i as f64 / fps)
                .take_while(|t| *t < end)
                .collect();
        }
        Ok(Self {
            start,
            end,
            fps,
            times,
            sound,
        })
    }
}

fn describe(context: &ToolContext) -> bool {
    !context.native_video
        && context.inspect_image.is_some()
        && context
            .modalities
            .as_deref()
            .is_none_or(|m| !m.iter().any(|kind| kind == "image"))
}
fn filters(
    args: &Args,
    range: &Range,
    native: bool,
    sheet: bool,
    selected: Option<&str>,
) -> String {
    let mut filters = vec![format!(
        "fps=fps={}:start_time=0:round=up:eof_action=pass",
        range.fps
    )];
    if let Some(c) = &args.crop {
        filters.push(format!(
            "crop={}:{}:{}:{}:exact=1",
            c.width, c.height, c.x, c.y
        ));
    }
    match (args.width, args.height) {
        (Some(w), Some(h)) => filters.push(format!("scale={w}:{h}")),
        (Some(w), None) => filters.push(format!("scale={w}:-2")),
        (None, Some(h)) => filters.push(format!("scale=-2:{h}")),
        _ if !native => {
            let size = "scale='min(768,iw)':'min(768,ih)'";
            filters.push(format!(
                "{size}:force_original_aspect_ratio=decrease:force_divisible_by=2"
            ));
        }
        _ => {}
    }
    if sheet {
        if let Some(select) = selected {
            filters.push(format!("select='{select}'"));
        }
        let count = range.times.len();
        let columns = (count as f64).sqrt().ceil() as usize;
        filters.push(format!(
            "tile={columns}x{}:nb_frames={count}",
            count.div_ceil(columns)
        ));
    }
    filters.join(",")
}

async fn frames(
    path: &Path,
    folder: &Path,
    args: &Args,
    range: &mut Range,
    index: usize,
    context: &ToolContext,
) -> Result<Vec<ImagePart>> {
    let sheet = describe(context);
    if sheet && range.times.len() > 9 {
        let last = range.times.len() - 1;
        range.times = (0..9).map(|i| range.times[(i * last + 4) / 8]).collect();
        let select = (0..9)
            .map(|i| format!("eq(n\\,{})", (i * last + 4) / 8))
            .collect::<Vec<_>>()
            .join("+");
        return decode(
            path,
            folder,
            range,
            index,
            context,
            filters(args, range, false, true, Some(&select)),
            true,
        )
        .await;
    }
    let filter = filters(args, range, context.native_video, sheet, None);
    let images = decode(path, folder, range, index, context, filter, sheet).await?;
    if !sheet || images.is_empty() {
        range.times.truncate(images.len());
    }
    Ok(images)
}

async fn decode(
    path: &Path,
    folder: &Path,
    range: &Range,
    index: usize,
    context: &ToolContext,
    filter: String,
    sheet: bool,
) -> Result<Vec<ImagePart>> {
    let mut command = ffmpeg::decoder(path, range.start, range.end - range.start);
    let count = if sheet { 1 } else { range.times.len() };
    command
        .args([
            "-map",
            &format!("0:{index}"),
            "-an",
            "-vf",
            &filter,
            "-frames:v",
            &count.to_string(),
            "-q:v",
            "4",
            // Without it a range that has no picture is an error of the JPEG encoder.
            "-strict",
            "unofficial",
            "-threads",
            "1",
        ])
        .arg(folder.join("%03d.jpg"));
    ffmpeg::run(command, path, context).await?;
    let mut parts = Vec::new();
    for (i, &time) in range.times.iter().take(count).enumerate() {
        let file = folder.join(format!("{:03}.jpg", i + 1));
        // The picture can end before the sound does.
        if !file.exists() {
            break;
        }
        let mut part =
            read_image(&file).map_err(|_| Error::invalid("FFmpeg could not read this file."))?;
        part.at_seconds = Some(time);
        part.path = None;
        parts.push(part);
    }
    Ok(parts)
}

/// Whether the model takes the sound itself.
pub(super) fn hears(context: &ToolContext) -> bool {
    let kinds = context.modalities.iter().flat_map(|kinds| kinds.iter());
    context.native_video || kinds.into_iter().any(|kind| kind == "audio")
}

pub(super) async fn extract(
    path: &Path,
    args: Args,
    info: Info,
    context: &ToolContext,
    lines: &mut Vec<String>,
    data: &mut Value,
) -> Result<Vec<ImagePart>> {
    let native = context.native_video;
    let mut range = Range::new(&args, &info, native, hears(context))?;
    if !native
        && context
            .modalities
            .as_ref()
            .is_some_and(|m| !m.is_empty() && !m.iter().any(|kind| kind == "image"))
        && context.inspect_image.is_none()
        && !range.times.is_empty()
    {
        range.times.clear();
        lines.push(
            "Frames omitted because the model cannot see and no vision model is configured.".into(),
        );
    }
    let (start, end) = (range.start, range.end);
    let folder = Folder::new()?;
    let mut parts = Vec::new();
    let mut ways = Vec::new();
    let mut direct = Vec::new();
    lines.push(format!("Fragment: {start}-{end} s"));
    if let Some(index) = info.stream.filter(|_| !range.times.is_empty()) {
        let mut images = frames(path, &folder.0, &args, &mut range, index, context).await?;
        let times = range
            .times
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        if images.is_empty() {
            lines.push("Frames: none, the picture ends before this fragment.".into());
        } else {
            lines.push(format!("Frames: {times} s"));
        }
        if images.is_empty() {
        } else if let Some(inspect) = context.inspect_image.as_ref().filter(|_| describe(context)) {
            let focus = format!("Tile times from left to right, top to bottom: {times} s.");
            lines.push(inspect(images.remove(0), Some(focus), context.signal.clone()).await?);
            lines.push("Method: frames described by the vision model".into());
            ways.push("described");
        } else {
            parts.extend(images);
            direct.push("frames");
            ways.push("frames");
        }
    }
    if range.sound && !hears(context) {
        ways.push("unheard");
    } else if range.sound {
        let file = folder.0.join("sound.wav");
        let mut command = ffmpeg::decoder(path, start, end - start);
        command
            .args(["-map", "0:a:0", "-vn", "-ac", "1", "-ar", "16000"])
            .args(["-c:a", "pcm_s16le"])
            .arg(&file);
        ffmpeg::run(command, path, context).await?;
        lines.push(format!("Sound: {start}-{end} s"));
        let bytes = tokio::fs::read(file).await?;
        parts.push(ImagePart {
            media_type: "audio/wav".into(),
            data: base64(&bytes).into(),
            name: Some("sound.wav".into()),
            at_seconds: Some(start),
            estimated_tokens: Some(((end - start) * 10.).ceil() as u64),
            path: None,
            inline: None,
        });
        ways.push("audio");
        direct.push("sound");
    }
    if !direct.is_empty() {
        lines.push(format!("Method: {} from the file", direct.join(" and ")));
    }
    data["startSeconds"] = json!(start);
    data["endSeconds"] = json!(end);
    data["frameTimes"] = json!(range.times);
    data["methods"] = json!(ways);
    Ok(parts)
}
