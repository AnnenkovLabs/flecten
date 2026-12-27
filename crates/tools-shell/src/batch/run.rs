//! One run of a script, from its file to its report.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fl_base::hash::uuid;
use fl_base::paths::{canonical_path, temp_dir};
use fl_base::{Result, strings};
use fl_events::ToolResult;
use fl_exec::CommandEnd;
use fl_ports::{Deadline, Tool, ToolContext};
use fl_tool_util::prepare_scratch;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio::time::timeout;

use super::exchange::Told;
use super::output::Finished;
use super::rpc::Rpc;
use super::runner::Runner;
use super::scratch::ScratchTools;
use super::spawn::{ScriptProcess, collect};
use crate::support::failed;

/// How long the calls of a stopped script get to stop as well.
const CALL_GRACE: Duration = Duration::from_secs(5);

pub(super) async fn run(
    code: &str,
    limit: Duration,
    context: &ToolContext,
    fallback: &Arc<[Arc<dyn Tool>]>,
) -> Result<ToolResult> {
    if context.signal.is_aborted() {
        return Ok(failed("batch_exec aborted before start."));
    }
    let deadline = Deadline::new(limit);
    prepare_scratch(context.scratch_dir.as_deref())?;
    let base = context.scratch_dir.as_deref().map_or_else(
        || {
            temp_dir()
                .join("flecten-batch-exec")
                .join(&*context.session_id)
        },
        Path::to_path_buf,
    );
    // The sandbox of macOS knows folders by their real path, not by a link to them.
    let base = canonical_path(&base)?;
    let folder = base.join("batch-exec");
    tokio::fs::create_dir_all(&folder).await?;
    let runner = Runner::new(code, format!("run-{}.ts", uuid()));
    let file = RunnerFile(folder.join(runner.name()));
    tokio::fs::write(&file.0, &runner.source).await?;

    let mut script = match ScriptProcess::start(&file.0, context, &[]) {
        Ok(script) => script,
        Err(error) => return Ok(failed(error.message)),
    };
    let mut inner = deadline.pausing(context.clone());
    inner.signal = context.signal.child();
    let scratch = ScratchTools {
        folder: base.join("tools"),
    };
    let rpc = Arc::new(Rpc::new(
        inner.clone(),
        fallback.clone(),
        scratch,
        deadline.clone(),
    ));

    let (mut told, mut errors) = (Told::default(), Vec::new());
    let mut calls = JoinSet::new();
    let mut writer = JoinSet::new();
    let (answers, outbox) = mpsc::unbounded_channel();
    if let Some(stdin) = script.stdin.take() {
        writer.spawn(write(stdin, outbox));
    }
    let (stdout, stderr) = (script.stdout.take(), script.stderr.take());
    let pipes = async {
        tokio::join!(
            listen(stdout, &mut told, &mut calls, &rpc, answers),
            collect(stderr, &mut errors),
        );
    };
    let (mut end, exit) = script
        .finish(pipes, deadline.expired(), &context.signal)
        .await?;

    // Calls that the script did not wait for still count, as long as there is time.
    if end == CommandEnd::Finished {
        tokio::select! {
            () = settled(&mut calls) => {}
            () = deadline.expired() => end = CommandEnd::TimedOut,
            _ = context.signal.cancelled() => end = CommandEnd::Aborted,
        }
    }
    if end != CommandEnd::Finished {
        inner.signal.cancel();
        let _ = timeout(CALL_GRACE, settled(&mut calls)).await;
    }
    let errors = strings::lossy(errors);
    let finished = Finished {
        told,
        errors: runner.remap(strings::trim(&errors)),
        exit_code: exit.code,
        stopped: match end {
            CommandEnd::Finished => None,
            CommandEnd::Aborted => Some("batch_exec aborted.".to_owned()),
            CommandEnd::TimedOut => Some(format!(
                "batch_exec timed out after {}ms.",
                limit.as_millis()
            )),
        },
        edited: rpc.edited(),
    };
    Ok(finished.report())
}

/// The file of a runner, which goes away with the run.
struct RunnerFile(PathBuf);

impl Drop for RunnerFile {
    fn drop(&mut self) {
        // What is left of a failure here is a small file in a temporary folder.
        let _ = std::fs::remove_file(&self.0);
    }
}

async fn settled(calls: &mut JoinSet<()>) {
    while calls.join_next().await.is_some() {}
}

/// Takes the output of the script line by line and starts its calls.
async fn listen(
    stdout: Option<ChildStdout>,
    told: &mut Told,
    calls: &mut JoinSet<()>,
    rpc: &Arc<Rpc>,
    answers: mpsc::UnboundedSender<String>,
) {
    let Some(stdout) = stdout else {
        return;
    };
    let mut lines = BufReader::new(stdout).split(b'\n');
    // What came before an error is still the output.
    while let Ok(Some(line)) = lines.next_segment().await {
        if let Some(call) = told.take(&strings::lossy(line)) {
            let (rpc, answers) = (rpc.clone(), answers.clone());
            calls.spawn(async move {
                // The script may have ended meanwhile.
                let _ = answers.send(rpc.answer(call).await);
            });
        }
    }
}

async fn write(mut stdin: ChildStdin, mut outbox: mpsc::UnboundedReceiver<String>) {
    while let Some(answer) = outbox.recv().await {
        if stdin.write_all(answer.as_bytes()).await.is_err() {
            return;
        }
    }
}
