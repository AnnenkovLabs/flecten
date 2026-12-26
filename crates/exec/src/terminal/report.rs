//! Command output as the model reads it.

use fl_base::strings::is_space;
use fl_base::utf16;
use fl_text::{fold_command_output, strip_ansi};

/// A finished command, or one that is no longer waited for.
#[derive(Debug, Clone, Copy, Default)]
pub struct CommandReport<'a> {
    pub exit_code: Option<i64>,
    pub signal: Option<&'a str>,
    pub stdout: &'a str,
    pub stderr: &'a str,
    pub truncated: bool,
    pub timed_out: bool,
}

/// Both outputs and how the command ended, when that was not with 0.
pub fn format_command_report(report: &CommandReport<'_>) -> String {
    let stdout = clean_terminal_stream_text(report.stdout, report.exit_code);
    let stderr = clean_terminal_stream_text(report.stderr, report.exit_code);
    let mut parts = Vec::new();
    if !stderr.is_empty() {
        parts.push(if stdout.is_empty() {
            stderr
        } else {
            format!("stderr:\n{stderr}")
        });
    }
    if !stdout.is_empty() {
        parts.insert(0, stdout);
    }
    let mut ending = Vec::new();
    if let Some(code) = report.exit_code.filter(|&code| code != 0) {
        ending.push(format!("exit code {code}"));
    }
    if let Some(signal) = report.signal {
        ending.push(format!("signal {signal}"));
    }
    if report.timed_out {
        ending.push("timed out".to_owned());
    }
    if !ending.is_empty() {
        parts.push(format!("[{}]", ending.join(", ")));
    }
    if report.truncated {
        parts.push("[... output truncated ...]".to_owned());
    }
    if parts.is_empty() {
        return "(no output)\n".to_owned();
    }
    parts.join("\n\n") + "\n"
}

/// Output without control sequences: lines redrawn with a carriage return in their last state,
/// repeated lines counted and passing noise folded. Without an exit code nothing is known to have
/// passed.
pub fn clean_terminal_stream_text(text: &str, exit_code: Option<i64>) -> String {
    if is_binary(text) {
        return format!("[binary output: {} bytes omitted]", text.len());
    }
    let text = strip_ansi(text).replace("\r\n", "\n");
    let drawn: Vec<String> = text.split('\n').map(last_state).collect();
    let end = drawn
        .iter()
        .rposition(|line| line.contains(|char| !is_space(char)))
        .map_or(0, |last| last + 1);
    if end == 0 {
        return String::new();
    }
    let folded = fold_command_output(&drawn[..end].join("\n"), exit_code != Some(0));
    let text = collapse_repeated(&folded);
    text.trim_end_matches(is_space).to_owned()
}

fn is_binary(text: &str) -> bool {
    const SAMPLE_UNITS: usize = 4096;
    let (mut units, mut odd) = (0_u32, 0_u32);
    for unit in text.encode_utf16().take(SAMPLE_UNITS) {
        units += 1;
        match unit {
            0 => return true,
            0xfffd => odd += 1,
            0x08..=0x0a | 0x0d | 0x1b => {}
            1..0x20 => odd += 1,
            _ => {}
        }
    }
    f64::from(odd) > f64::from(units) * 0.15
}

/// What a line shows after each carriage return wrote over its start.
fn last_state(line: &str) -> String {
    let mut shown = String::new();
    for part in line.split('\r').filter(|part| !part.is_empty()) {
        let rest = utf16::byte_index(&shown, utf16::len(part));
        shown.replace_range(..rest, part);
    }
    shown
}

fn collapse_repeated(text: &str) -> String {
    const MIN_REPEATS: usize = 4;
    let lines: Vec<&str> = text.split('\n').collect();
    let mut kept = Vec::with_capacity(lines.len());
    for run in lines.chunk_by(|a, b| a == b) {
        if run.len() < MIN_REPEATS || run[0].chars().all(is_space) {
            kept.extend(run.iter().map(|&line| line.to_owned()));
        } else {
            kept.push(run[0].to_owned());
            kept.push(format!("... [repeated {} more times] ...", run.len() - 1));
        }
    }
    kept.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(text: &str) -> String {
        clean_terminal_stream_text(text, Some(1))
    }

    #[test]
    fn shows_the_last_state_of_redrawn_lines() {
        assert_eq!(clean("10%\r50%\r100%\r\ndone\n"), "100%\ndone");
        assert_eq!(clean("longer text\rshort\n"), "shortr text");
        assert_eq!(clean("\u{1b}[31mred\u{1b}[0m  \n \n\n"), "red");
        assert_eq!(clean(" \n\r\n"), "");
    }

    #[test]
    fn counts_repeated_lines() {
        assert_eq!(clean("a\na\na\nb"), "a\na\na\nb");
        assert_eq!(
            clean("a\na\na\na\nb"),
            "a\n... [repeated 3 more times] ...\nb"
        );
        assert_eq!(clean("a\n\n\n\n\n\nb"), "a\n\nb");
    }

    #[test]
    fn leaves_out_binary_output() {
        assert_eq!(clean("a\0b"), "[binary output: 3 bytes omitted]");
        assert_eq!(
            clean("\u{fffd}\u{fffd}ab"),
            "[binary output: 8 bytes omitted]"
        );
        assert_eq!(clean("\t\u{8}\u{1b}[1mab"), "\t\u{8}ab");
    }

    #[test]
    fn a_report_names_the_streams_and_the_ending() {
        let report = CommandReport {
            exit_code: Some(2),
            stdout: "out\n",
            stderr: "bad\n",
            truncated: true,
            ..CommandReport::default()
        };
        assert_eq!(
            format_command_report(&report),
            "out\n\nstderr:\nbad\n\n[exit code 2]\n\n[... output truncated ...]\n"
        );
        let report = CommandReport {
            stderr: "bad",
            signal: Some("SIGKILL"),
            timed_out: true,
            ..CommandReport::default()
        };
        assert_eq!(
            format_command_report(&report),
            "bad\n\n[signal SIGKILL, timed out]\n"
        );
        let report = CommandReport {
            exit_code: Some(0),
            ..CommandReport::default()
        };
        assert_eq!(format_command_report(&report), "(no output)\n");
    }
}
