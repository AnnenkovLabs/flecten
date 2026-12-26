//! The full output of a call on disk, and the part of it the model reads.

use std::path::{Path, PathBuf};

use fl_base::redact::Redactor;
use fl_base::truncate::line_count;
use fl_ports::ToolLimits;
use fl_text::{smart_excerpt_command_output, truncate_lines, truncate_middle};

const DEFAULT_MAX_OUTPUT_BYTES: usize = 50_000;
const COMMAND_INLINE_MAX_BYTES: usize = 16_000;
const COMMAND_INLINE_MAX_LINES: usize = 600;

pub(crate) struct LogInput<'a> {
    pub tool: &'a str,
    pub call_id: &'a str,
    pub text: &'a str,
    pub log_dir: &'a Path,
    pub limits: ToolLimits,
    /// A log the tool wrote itself.
    pub existing: Option<&'a str>,
    pub secrets: &'a [String],
}

pub(crate) struct ToolLog {
    pub excerpt: String,
    /// `None` when the file could not be written.
    pub path: Option<String>,
    pub truncated: bool,
}

fn sanitize(value: &str) -> String {
    let name: String = value
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-' => c,
            _ => '_',
        })
        .take(80)
        .collect();
    if name.is_empty() { "tool".into() } else { name }
}

async fn save(input: &LogInput<'_>) -> Option<PathBuf> {
    let name = format!(
        "{}-{}-{}.log",
        sanitize(input.tool),
        sanitize(input.call_id),
        fl_base::hash::uuid()
    );
    let path = input.log_dir.join(name);
    let text = Redactor::new(input.secrets).text(input.text).into_owned();
    tokio::fs::create_dir_all(input.log_dir).await.ok()?;
    tokio::fs::write(&path, text).await.ok()?;
    Some(path)
}

pub(crate) async fn write_tool_log(input: LogInput<'_>) -> ToolLog {
    let path = match input.existing {
        Some(path) => Some(path.to_owned()),
        None => save(&input)
            .await
            .map(|path| path.to_string_lossy().into_owned()),
    };
    let (excerpt, truncated) = excerpt(&input, path.as_deref());
    ToolLog {
        excerpt,
        path,
        truncated,
    }
}

fn excerpt(input: &LogInput<'_>, path: Option<&str>) -> (String, bool) {
    let limits = input.limits;
    match input.tool {
        "read" => (input.text.to_owned(), false),
        "bash" | "terminal" => {
            let compact = limits.max_output_bytes == DEFAULT_MAX_OUTPUT_BYTES;
            let max_bytes = if compact {
                COMMAND_INLINE_MAX_BYTES
            } else {
                limits.max_output_bytes
            };
            let max_lines = if compact {
                limits.max_output_lines.min(COMMAND_INLINE_MAX_LINES)
            } else {
                limits.max_output_lines
            };
            let footer = path.map_or_else(String::new, |path| {
                format!("\n[full output: {path}, {} lines]", line_count(input.text))
            });
            let footed = !footer.is_empty() && max_bytes > footer.len() + 128;
            let budget = max_bytes - if footed { footer.len() } else { 0 };
            let mut excerpt = smart_excerpt_command_output(input.text, budget, max_lines);
            if excerpt.truncated && footed {
                excerpt.text.push_str(&footer);
            }
            (excerpt.text, excerpt.truncated)
        }
        _ => {
            let by_lines = truncate_lines(input.text, limits.max_output_lines);
            let by_bytes = truncate_middle(&by_lines.text, limits.max_output_bytes);
            (by_bytes.text, by_lines.truncated || by_bytes.truncated)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_usual_limit_shows_less_of_a_command_and_an_own_limit_is_kept() {
        let dir = fl_base::testing::temp_dir();
        let big: Vec<String> = (0..700)
            .map(|line| format!("line {line}: {}", "b".repeat(35)))
            .collect();
        for (text, max_output_bytes, most) in [
            (
                big.join("\n"),
                DEFAULT_MAX_OUTPUT_BYTES,
                COMMAND_INLINE_MAX_BYTES,
            ),
            ("x".repeat(2000), 200, 200),
        ] {
            let log = write_tool_log(LogInput {
                tool: "bash",
                call_id: "c",
                text: &text,
                log_dir: &dir,
                limits: ToolLimits {
                    max_output_bytes,
                    ..fl_ports::testing::tool_limits()
                },
                existing: None,
                secrets: &[],
            })
            .await;
            assert!(
                log.truncated && log.excerpt.len() <= most,
                "{}",
                log.excerpt.len()
            );
            let footer = format!("\n[full output: {}, 700 lines]", log.path.expect("a log"));
            assert_eq!(log.excerpt.ends_with(&footer), max_output_bytes > 200);
        }
    }
}
