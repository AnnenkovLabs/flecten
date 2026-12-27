//! Bounded child processes and stream metadata.

use fl_base::{Error, Result, abortable};
use fl_events::message::MediaFacts;
use fl_ports::ToolContext;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

pub(super) struct Folder(pub PathBuf);
impl Folder {
    pub fn new() -> Result<Self> {
        let path = fl_base::paths::temp_dir().join(fl_base::hash::uuid());
        std::fs::create_dir_all(fl_base::paths::temp_dir())?;
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn decoder(path: &Path, start: f64, length: f64) -> Command {
    let mut command = Command::new("ffmpeg");
    command
        .args([
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "file,pipe",
            "-ss",
            &start.to_string(),
            "-i",
        ])
        .arg(path)
        .args(["-t", &length.to_string()]);
    command
}

pub async fn run(mut command: Command, path: &Path, context: &ToolContext) -> Result<Vec<u8>> {
    command.stdin(Stdio::null()).kill_on_drop(true);
    let signal = context.signal.with_timeout(Duration::from_secs(180));
    let result = abortable(Box::pin(async move { Ok(command.output().await) }), &signal).await?;
    let output = result.map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            Error::invalid(
                "FFmpeg is not installed. Install FFmpeg (it includes ffprobe) and try again.",
            )
        } else {
            Error::invalid("FFmpeg could not read this file.")
        }
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let last = stderr
            .lines()
            .last()
            .unwrap_or_default()
            .replace(path.to_string_lossy().as_ref(), "file");
        let detail = if last.contains(['/', '\\']) {
            ""
        } else {
            last.as_str()
        };
        return Err(Error::invalid(format!(
            "FFmpeg could not read this file. {detail}"
        )));
    }
    Ok(output.stdout)
}

#[derive(Deserialize)]
struct Probe {
    format: Format,
    streams: Vec<Stream>,
}
#[derive(Deserialize)]
struct Format {
    duration: Option<String>,
}
#[derive(Deserialize)]
struct Stream {
    index: usize,
    codec_type: String,
    width: Option<u32>,
    height: Option<u32>,
    avg_frame_rate: Option<String>,
    r_frame_rate: Option<String>,
    disposition: Option<Disposition>,
    side_data_list: Option<Vec<Side>>,
    tags: Option<Tags>,
}
#[derive(Deserialize)]
struct Disposition {
    attached_pic: u8,
}
#[derive(Deserialize)]
struct Side {
    rotation: Option<i32>,
}
#[derive(Deserialize)]
struct Tags {
    rotate: Option<String>,
}
fn rate(rate: &str) -> Option<f64> {
    let (n, d) = rate.split_once('/')?;
    let fps = n.parse::<f64>().ok()? / d.parse::<f64>().ok()?;
    (fps.is_finite() && fps > 0.).then_some(fps)
}
pub(super) struct Info {
    pub facts: MediaFacts,
    pub stream: Option<usize>,
}
impl std::ops::Deref for Info {
    type Target = MediaFacts;
    fn deref(&self) -> &MediaFacts {
        &self.facts
    }
}
pub async fn probe(path: &Path, context: &ToolContext) -> Result<Info> {
    let mut command = Command::new("ffprobe");
    command
        .args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
            "-protocol_whitelist",
            "file,pipe",
            "-i",
        ])
        .arg(path);
    let output = run(command, path, context).await?;
    let bad = || Error::invalid("FFmpeg could not read this file.");
    let probe: Probe = serde_json::from_slice(&output).map_err(|_| bad())?;
    let duration = probe.format.duration.ok_or_else(|| {
        Error::invalid(
            "This recording does not say how long it is. Copy it into a new file with `ffmpeg -i <file> -c copy <new file>.mkv` and read that one.",
        )
    })?;
    let duration_seconds = duration
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.)
        .ok_or_else(bad)?;
    let has_audio = probe.streams.iter().any(|s| s.codec_type == "audio");
    let video = probe.streams.iter().find(|s| {
        s.codec_type == "video" && s.disposition.as_ref().is_none_or(|d| d.attached_pic == 0)
    });
    let mut facts = MediaFacts {
        duration_seconds,
        width: None,
        height: None,
        source_fps: None,
        has_audio,
    };
    if let Some(v) = video {
        let rotation = v
            .side_data_list
            .iter()
            .flatten()
            .find_map(|side| side.rotation)
            .or_else(|| v.tags.as_ref()?.rotate.as_ref()?.parse().ok())
            .unwrap_or_default();
        (facts.width, facts.height) = if rotation % 180 != 0 {
            (v.height, v.width)
        } else {
            (v.width, v.height)
        };
        facts.source_fps = v
            .avg_frame_rate
            .as_deref()
            .and_then(rate)
            .or_else(|| v.r_frame_rate.as_deref().and_then(rate));
    }
    Ok(Info {
        facts,
        stream: video.map(|v| v.index),
    })
}
