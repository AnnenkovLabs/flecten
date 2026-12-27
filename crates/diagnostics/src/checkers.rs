//! Checks of one file without a language server: JSON, JavaScript and TypeScript syntax, Python
//! and shell scripts.

use std::ffi::OsStr;
use std::path::Path;
use std::process::{Output, Stdio};
use std::time::Duration;

use fl_base::Abort;
use fl_base::env::which;
use fl_ports::DiagnosticItem;
use serde_json::Value;

const SUBPROCESS_TIMEOUT: Duration = Duration::from_millis(1500);
const PYTHON_AST_SCRIPT: &str = "import ast,json,sys\np=sys.argv[1]\ntry:\n ast.parse(open(p,\"r\",encoding=\"utf-8\").read(),filename=p)\n print(\"[]\")\nexcept SyntaxError as e:\n print(json.dumps([{\"line\":e.lineno or 1,\"column\":e.offset or 1,\"code\":\"SyntaxError\",\"message\":e.msg or str(e)}]))\n";

fn item(
    file: &Path,
    line: u32,
    column: u32,
    code: Option<&str>,
    source: &str,
    message: String,
) -> DiagnosticItem {
    DiagnosticItem {
        file: file.to_string_lossy().into_owned(),
        line,
        column,
        severity: None,
        code: code.map(str::to_owned),
        source: Some(source.to_owned()),
        message,
    }
}

async fn run(program: &Path, args: &[&OsStr], cwd: &Path, signal: &Abort) -> Option<Output> {
    if signal.is_aborted() {
        return None;
    }
    let mut command = tokio::process::Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    tokio::select! {
        output = tokio::time::timeout(SUBPROCESS_TIMEOUT, command.output()) => output.ok()?.ok(),
        _ = signal.cancelled() => None,
    }
}

fn check_json(file: &Path, content: &str) -> Vec<DiagnosticItem> {
    let Err(error) = serde_json::from_str::<serde::de::IgnoredAny>(content) else {
        return Vec::new();
    };
    // Without the position, so that an old error that only moved is not told as new.
    let full = error.to_string();
    let reason = full
        .rsplit_once(" at line ")
        .map_or(full.as_str(), |(reason, _)| reason);
    let message = format!("JSON Parse error: {reason}");
    vec![item(file, 1, 1, Some("JSON"), "json", message)]
}

fn check_js_ts(file: &Path, content: &str) -> Vec<DiagnosticItem> {
    let Some((at, message)) = fl_tool_util::first_syntax_error(content, &file.to_string_lossy())
    else {
        return Vec::new();
    };
    let (line, column) = (at.line as u32, at.column as u32);
    vec![item(
        file,
        line,
        column,
        Some("SyntaxError"),
        "bun",
        message,
    )]
}

fn parse_list(stdout: &[u8]) -> Option<Vec<Value>> {
    fl_base::json::from_slice(stdout).ok()
}

fn number(value: &Value) -> u32 {
    value.as_u64().map_or(1, |number| number as u32)
}

async fn check_python(file: &Path, cwd: &Path, signal: &Abort) -> Vec<DiagnosticItem> {
    if let Some(ruff) = which("ruff") {
        let mut args: Vec<&OsStr> = [
            "check",
            "--no-cache",
            "--output-format",
            "json",
            "--select",
            "E9,F63,F7,F82",
        ]
        .iter()
        .map(OsStr::new)
        .collect();
        args.push(file.as_os_str());
        let output = run(&ruff, &args, cwd, signal).await;
        if let Some(entries) = output.and_then(|output| parse_list(&output.stdout)) {
            return entries
                .iter()
                .map(|entry| {
                    item(
                        file,
                        number(&entry["location"]["row"]),
                        number(&entry["location"]["column"]),
                        entry["code"].as_str(),
                        "ruff",
                        entry["message"]
                            .as_str()
                            .unwrap_or("Python diagnostic")
                            .to_owned(),
                    )
                })
                .collect();
        }
    }
    let Some(python) = which("python3").or_else(|| which("python")) else {
        return Vec::new();
    };
    // Isolated, or a `json.py` of the workspace would be imported and run.
    let args = [
        OsStr::new("-I"),
        OsStr::new("-c"),
        OsStr::new(PYTHON_AST_SCRIPT),
        file.as_os_str(),
    ];
    let output = run(&python, &args, cwd, signal).await;
    let entries = output.and_then(|output| parse_list(&output.stdout));
    entries
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            item(
                file,
                number(&entry["line"]),
                number(&entry["column"]),
                Some(entry["code"].as_str().unwrap_or("SyntaxError")),
                "python",
                entry["message"]
                    .as_str()
                    .unwrap_or("Syntax error")
                    .to_owned(),
            )
        })
        .collect()
}

fn bash_line_number(line: &str) -> u32 {
    let digits: String = line
        .split_once(": line ")
        .map(|(_, rest)| rest.chars().take_while(char::is_ascii_digit).collect())
        .unwrap_or_default();
    digits.parse().ok().filter(|line| *line > 0).unwrap_or(1)
}

async fn check_bash(file: &Path, cwd: &Path, signal: &Abort) -> Vec<DiagnosticItem> {
    let Some(bash) = which("bash") else {
        return Vec::new();
    };
    let args = [OsStr::new("-n"), file.as_os_str()];
    match run(&bash, &args, cwd, signal).await {
        Some(output) if !output.status.success() => String::from_utf8_lossy(&output.stderr)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .take(6)
            .map(|line| {
                let number = bash_line_number(line);
                item(
                    file,
                    number,
                    1,
                    Some("SyntaxError"),
                    "bash",
                    line.to_owned(),
                )
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether [`run_fast_native_check`] looks at files of this kind at all.
pub(crate) fn has_fast_check(file: &Path) -> bool {
    let extension = crate::extension(file);
    let extension = extension.as_str();
    matches!(extension, "json" | "py" | "sh" | "bash")
        || crate::JS_TS_EXTENSIONS.contains(&extension)
}

/// What the file of this kind shows without a server; empty for kinds nothing local checks.
pub fn run_fast_native_check<'a>(
    file: &'a Path,
    content: &'a str,
    cwd: &'a Path,
    signal: &'a Abort,
) -> fl_base::BoxFuture<'a, Vec<DiagnosticItem>> {
    Box::pin(async move {
        match crate::extension(file).as_str() {
            "json" => check_json(file, content),
            extension if crate::JS_TS_EXTENSIONS.contains(&extension) => check_js_ts(file, content),
            "py" => check_python(file, cwd, signal).await,
            "sh" | "bash" => check_bash(file, cwd, signal).await,
            _ => Vec::new(),
        }
    })
}
