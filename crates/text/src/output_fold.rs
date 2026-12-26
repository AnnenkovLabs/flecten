//! Folding of command output: runs of passing tests and of blank lines.

use crate::js;

const PASSING_COLLAPSE_MIN: usize = 4;
const BLANK_COLLAPSE_MIN: usize = 3;
const LONG_OUTPUT_LINE_THRESHOLD: usize = 80;

const PASSING_PREFIXES: [&str; 5] = ["✓ ", "✔ ", "PASS ", "[PASS]", "(pass)"];

const ERROR_PREFIXES: [&str; 11] = [
    "✖ ",
    "✗ ",
    "✘ ",
    "× ",
    "(fail) ",
    "FAIL",
    "ERROR",
    "Traceback",
    "panic:",
    "FATAL",
    "fatal:",
];

const ERROR_MARKS: [&str; 12] = [
    " FAILED",
    "... FAILED",
    " ERROR",
    "[ERROR]",
    "Error:",
    "Exception:",
    "AssertionError",
    "SyntaxError",
    "TypeError",
    "ReferenceError",
    " panic:",
    "error[",
];

/// Whether a line reports a passing test.
pub fn is_passing_test_line(line: &str) -> bool {
    let s = js::trim(line);
    let passing = PASSING_PREFIXES.iter().any(|p| s.starts_with(p))
        || s.starts_with("passed ")
        || s.ends_with(" ... ok")
        || s.starts_with("ok ")
        || s.starts_with("ok\t");
    passing && !s.contains("FAIL") && !s.contains("ERROR")
}

/// Whether a line reports an error or a failure.
pub fn is_error_signal_line(line: &str) -> bool {
    let s = js::trim(line);
    if PASSING_PREFIXES.iter().any(|p| s.starts_with(p)) {
        return false;
    }
    ERROR_PREFIXES.iter().any(|p| s.starts_with(p))
        || ERROR_MARKS.iter().any(|m| s.contains(m))
        || s.contains("error TS")
        || s.contains(" FATAL")
}

fn collapse_blank_runs(text: &str) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    let mut blanks = 0;
    // Three or more blank lines leave one.
    let shrink = |out: &mut Vec<&str>, blanks: usize| {
        if blanks >= BLANK_COLLAPSE_MIN {
            out.truncate(out.len() - (BLANK_COLLAPSE_MIN - 2));
        }
    };
    for line in text.split('\n') {
        if js::trim(line).is_empty() {
            blanks += 1;
            if blanks < BLANK_COLLAPSE_MIN {
                out.push(line);
            }
            continue;
        }
        shrink(&mut out, blanks);
        blanks = 0;
        out.push(line);
    }
    shrink(&mut out, blanks);
    out
}

fn flush_passing(out: &mut Vec<String>, passing: &mut Vec<&str>) {
    if passing.len() >= PASSING_COLLAPSE_MIN {
        let count = passing.len();
        out.push(format!("... [{count} passing test lines omitted] ..."));
    } else {
        out.extend(passing.iter().map(|line| (*line).to_owned()));
    }
    passing.clear();
}

/// Folds passing tests in failed, erroneous or long output, and collapses blank runs.
///
/// `failed` is true for a command that ran and did not exit with zero, a killed one included.
pub fn fold_command_output(text: &str, failed: bool) -> String {
    if text.is_empty() {
        return String::new();
    }
    let lines = collapse_blank_runs(text);
    let fold = failed
        || lines.len() > LONG_OUTPUT_LINE_THRESHOLD
        || lines.iter().any(|line| is_error_signal_line(line));
    if !fold {
        return lines.join("\n");
    }
    let mut out = Vec::new();
    let mut passing = Vec::new();
    for line in lines {
        if is_passing_test_line(line) {
            passing.push(line);
        } else {
            flush_passing(&mut out, &mut passing);
            out.push(line.to_owned());
        }
    }
    flush_passing(&mut out, &mut passing);
    out.join("\n")
}
