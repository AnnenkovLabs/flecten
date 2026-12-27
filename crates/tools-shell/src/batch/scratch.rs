//! Scripts that the model saves for later calls of the same session.

use std::path::PathBuf;
use std::time::Duration;

use fl_base::json::stringify;
use fl_base::process::feed;
use fl_base::strings::lossy;
use fl_base::{Error, Result, utf16};
use fl_exec::CommandEnd;
use fl_ports::{Deadline, ToolContext};
use serde_json::{Value, json};

use super::spawn::{ScriptProcess, collect};

const MAX_CODE_CHARS: usize = 64_000;
const MIN_TIME: Duration = Duration::from_millis(250);

/// The saved scripts of a session.
pub(super) struct ScratchTools {
    pub folder: PathBuf,
}

fn check(name: &str) -> Result<()> {
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
    if (1..=48).contains(&name.len()) && name.bytes().all(allowed) {
        return Ok(());
    }
    Err(Error::invalid(
        "Invalid scratch tool name: use 1-48 alphanumeric, '-', or '_' characters.",
    ))
}

impl ScratchTools {
    fn path(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.ts"))
    }

    pub async fn save(&self, name: &str, code: &str) -> Result<Value> {
        check(name)?;
        if !(1..=MAX_CODE_CHARS).contains(&utf16::len(code)) {
            return Err(Error::invalid(format!(
                "Scratch tool code must be 1 to {MAX_CODE_CHARS} characters."
            )));
        }
        let path = self.path(name);
        tokio::fs::create_dir_all(&self.folder).await?;
        tokio::fs::write(&path, code).await?;
        Ok(json!({ "name": name, "path": path }))
    }

    pub async fn list(&self) -> Result<Value> {
        let mut names = Vec::new();
        if tokio::fs::try_exists(&self.folder).await? {
            let mut entries = tokio::fs::read_dir(&self.folder).await?;
            while let Some(entry) = entries.next_entry().await? {
                let name = entry.file_name();
                names.extend(
                    name.to_string_lossy()
                        .strip_suffix(".ts")
                        .map(str::to_owned),
                );
            }
        }
        names.sort();
        Ok(json!(names))
    }

    /// Runs a saved script, which finds `args` on its input and in `FLECTEN_TOOL_ARGS`.
    pub async fn run(
        &self,
        name: &str,
        args: &Value,
        context: &ToolContext,
        deadline: &Deadline,
    ) -> Result<Value> {
        check(name)?;
        let path = self.path(name);
        if !path.is_file() {
            return Err(Error::invalid(format!("Scratch tool not found: {name}")));
        }
        let payload = if args.is_null() {
            "{}".to_owned()
        } else {
            stringify(args)
        };
        let mut script = ScriptProcess::start(&path, context, &[("FLECTEN_TOOL_ARGS", &payload)])?;
        let input = script.stdin.take();
        let (stdout, stderr) = (script.stdout.take(), script.stderr.take());
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let pipes = async {
            let feeding = async {
                if let Some(input) = input {
                    feed(input, payload.clone().into_bytes()).await;
                }
            };
            tokio::join!(
                feeding,
                collect(stdout, &mut out),
                collect(stderr, &mut err)
            );
        };
        let expired = async {
            tokio::join!(deadline.expired(), tokio::time::sleep(MIN_TIME));
        };
        let (end, exit) = script.finish(pipes, expired, &context.signal).await?;
        if let Some(progress) = &context.progress {
            progress.alive();
        }
        if end != CommandEnd::Finished {
            context.signal.check()?;
            return Err(Error::invalid(format!("Scratch tool '{name}' timed out.")));
        }
        Ok(json!({
            "stdout": lossy(out),
            "stderr": lossy(err),
            "exitCode": exit.code,
        }))
    }
}
