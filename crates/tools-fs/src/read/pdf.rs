//! The text of a PDF, by `pdftotext`.

use std::io::ErrorKind;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use fl_base::{Result, abortable};
use fl_events::ToolResult;
use fl_ports::ToolContext;
use fl_tool_util::display_path;
use serde_json::json;
use tokio::process::Command;

use crate::support::{failed, split_lines, succeeded};

const TIMEOUT: Duration = Duration::from_secs(15);

fn page(text: &str) -> Option<u64> {
    let page: u64 = text.parse().ok()?;
    (page >= 1 && page.to_string() == text).then_some(page)
}

fn page_range(raw: &str) -> std::result::Result<(u64, u64), String> {
    let trimmed = raw.trim();
    let Some((left, right)) = trimmed.split_once('-') else {
        return page(trimmed).map(|page| (page, page)).ok_or_else(|| {
            format!("Invalid pages value \"{raw}\". Use a page number (\"3\") or range (\"1-5\").")
        });
    };
    match (page(left.trim()), page(right.trim())) {
        (Some(first), Some(last)) if last >= first && last - first > 25 => Err(format!(
            "Page range \"{raw}\" exceeds 25 pages per read call. Request a smaller range."
        )),
        (Some(first), Some(last)) if last >= first => Ok((first, last)),
        _ => Err(format!(
            "Invalid pages range \"{raw}\". Use \"start-end\", for example \"1-5\"."
        )),
    }
}

pub(super) async fn read(
    path: &Path,
    context: &ToolContext,
    pages: Option<&str>,
    offset: usize,
    limit: usize,
) -> Result<ToolResult> {
    let relative = display_path(&context.cwd, path);
    let range = match pages.map(page_range).transpose() {
        Ok(range) => range,
        Err(error) => return Ok(failed(error)),
    };
    let mut command = Command::new("pdftotext");
    command.arg("-layout");
    if let Some((first, last)) = range {
        command.args(["-f", &first.to_string(), "-l", &last.to_string()]);
    }
    command
        .arg(path)
        .arg("-")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let signal = context.signal.with_timeout(TIMEOUT);
    let run = async { Ok(command.output().await) };
    let output = match abortable(Box::pin(run), &signal).await {
        Ok(Ok(output)) => output,
        Ok(Err(error)) if error.kind() == ErrorKind::NotFound => {
            return Ok(failed(format!(
                "{relative} is a PDF file, and pdftotext is not installed on this host. Attach the PDF directly or install poppler-utils."
            )));
        }
        Ok(Err(error)) => {
            return Ok(failed(format!(
                "Could not extract text from PDF {relative}: {error}"
            )));
        }
        Err(_) if context.signal.is_aborted() => return Ok(failed("Read aborted")),
        Err(_) => {
            return Ok(failed(format!(
                "Could not extract text from PDF {relative}: timed out"
            )));
        }
    };
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let message = if message.is_empty() {
            output.status.to_string()
        } else {
            message
        };
        return Ok(failed(format!(
            "Could not extract text from PDF {relative}: {message}"
        )));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let lines = split_lines(&text);
    let start = offset - 1;
    let shown: Vec<String> = lines
        .iter()
        .enumerate()
        .skip(start)
        .take(limit)
        .map(|(at, line)| format!("{}: {line}", at + 1))
        .collect();
    let end = start + shown.len();
    let mut output = shown.join("\n");
    if output.is_empty() {
        output = "(PDF contains no extractable text)".into();
    } else if end < lines.len() {
        output.push_str(&format!(
            "\n\n[Showing lines {}-{end} of {}. Use offset={} or pages=\"start-end\" to continue.]",
            start + 1,
            lines.len(),
            end + 1
        ));
    }
    Ok(succeeded(
        output,
        json!({
            "kind": "read", "path": relative, "pdf": true,
            "totalLines": lines.len(), "start": start + 1, "end": end,
        }),
    ))
}
