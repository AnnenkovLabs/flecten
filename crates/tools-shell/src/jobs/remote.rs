//! Jobs on other machines. Every request goes through the guarded `bash` of the session.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use fl_base::Result;
use fl_base::hash::uuid;
use fl_base::json::{parse_as, stringify};
use fl_events::ToolResult;
use fl_ports::ToolContext;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::record::{RemoteJob, RemoteSnapshot, RemoteStatus, is_job_id, load, save};
use super::ssh::{SshHost, prepare_ssh};
use super::{JobsArgs, JobsOp};
use crate::bash::bash_tool;
use crate::support::{failed, failed_with, succeeded};

/// The program that starts, watches and stops a job on the other machine.
const RUNNER: &str = include_str!("remote-runner.py");
const DEFAULT_WAIT: Duration = Duration::from_secs(30);
const MAX_WAIT: Duration = Duration::from_secs(60);
const MAX_REQUEST: Duration = Duration::from_secs(15);
const POLL_INTERVAL: Duration = Duration::from_secs(1);

pub(super) async fn run(
    args: &JobsArgs,
    context: &ToolContext,
    ssh: &SshHost,
) -> Result<ToolResult> {
    let Some(tools) = context.tools.clone() else {
        return Ok(failed("Guarded execution is unavailable"));
    };
    let mut job = match find(args, context).await? {
        Ok(job) => job,
        Err(problem) => return Ok(failed(problem)),
    };
    let prepared = match prepare_ssh(&job.target, context, ssh).await? {
        Ok(prepared) => prepared,
        Err(refused) => return Ok(refused),
    };
    let bash = bash_tool();
    let wait = args
        .timeout_ms
        .map_or(DEFAULT_WAIT, Duration::from_millis)
        .min(MAX_WAIT);
    let deadline = Instant::now() + wait;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let request = json!({
            "command": command(args.op, &job, &prepared.arguments),
            "timeoutMs": left.clamp(Duration::from_millis(1), MAX_REQUEST).as_millis() as u64,
        });
        let reply = tools
            .invoke(bash.clone(), request, prepared.context.clone())
            .await;
        if !reply.ok {
            return Ok(unconfirmed(&job, reply));
        }
        let Some(state) = snapshot(&reply).filter(|state| state.id == job.id) else {
            return Ok(failed_with(
                "Remote response failed its job schema; the operation remains unconfirmed",
                json!({ "kind": "remote_job", "id": job.id, "state": "uncertain" }),
            ));
        };
        let runs = matches!(state.status, RemoteStatus::Starting | RemoteStatus::Running);
        job.state = Some(state.clone());
        save(context, &job).await?;
        if args.op != JobsOp::Wait || !runs || Instant::now() >= deadline {
            return Ok(report(&job, &state));
        }
        let pause = deadline
            .saturating_duration_since(Instant::now())
            .min(POLL_INTERVAL);
        context.signal.sleep(pause).await?;
    }
}

/// The job the call is about, or why there is none. A new one is saved before anything is sent, so
/// that a broken connection leaves a handle to ask about.
async fn find(
    args: &JobsArgs,
    context: &ToolContext,
) -> Result<std::result::Result<RemoteJob, &'static str>> {
    if args.op != JobsOp::Submit {
        let id = args.id.as_deref().filter(|id| is_job_id(id));
        let Some(id) = id else {
            return Ok(Err("Invalid remote job id"));
        };
        let known = load(context, id).await?;
        return Ok(known.ok_or("Remote job not found in this session"));
    }
    let (Some(target), Some(argv)) = (&args.remote, &args.argv) else {
        return Ok(Err("Remote submit requires remote and argv"));
    };
    let id = args
        .id
        .clone()
        .unwrap_or_else(|| format!("remote-{}", uuid()));
    if !is_job_id(&id) {
        return Ok(Err("Invalid remote job id"));
    }
    if let Some(known) = load(context, &id).await? {
        let same = known.target == *target && known.argv == *argv;
        return Ok(if same {
            Ok(known)
        } else {
            Err("Job id already belongs to another operation")
        });
    }
    let folder = target.cwd.trim_end_matches('/');
    let job = RemoteJob {
        directory: format!("{folder}/.flecten-jobs/{}/{id}", context.owner_session()),
        target: target.clone(),
        argv: argv.clone(),
        state: None,
        id,
    };
    save(context, &job).await?;
    Ok(Ok(job))
}

fn quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

fn quoted<'a>(words: impl IntoIterator<Item = &'a str>) -> String {
    words.into_iter().map(quote).collect::<Vec<_>>().join(" ")
}

/// The command line of one request. The shells of both machines read it, so it is quoted twice.
fn command(op: JobsOp, job: &RemoteJob, options: &[String]) -> String {
    let op = if op == JobsOp::Wait {
        JobsOp::Status
    } else {
        op
    };
    let mut request = json!({
        "op": op.as_str(),
        "id": job.id,
        "directory": job.directory,
        "cwd": job.target.cwd,
    });
    if op == JobsOp::Submit {
        request["argv"] = json!(job.argv);
        request["runner"] = json!(RUNNER);
    }
    let request = URL_SAFE_NO_PAD.encode(stringify(&request));
    let target = &job.target;
    let remote = quoted([target.python.as_str(), "-c", RUNNER, &request]);
    let user = target
        .user
        .as_ref()
        .map_or_else(String::new, |user| format!("{user}@"));
    let destination = format!("{user}{}", target.host);
    let port = target.port.to_string();
    let fixed = [
        "ssh",
        "-T",
        "-o",
        "BatchMode=yes",
        "-o",
        "ConnectTimeout=8",
        "-p",
        &port,
    ];
    quoted(
        fixed
            .into_iter()
            .chain(options.iter().map(String::as_str))
            .chain(["--", &destination, &remote]),
    )
}

/// The answer of the runner. The output of a result is cut to a size for the model, its data is not.
fn snapshot(reply: &ToolResult) -> Option<RemoteSnapshot> {
    let data = reply.data.as_ref();
    let whole = data
        .and_then(|data| data.get("output"))
        .and_then(Value::as_str);
    parse_as(whole.unwrap_or(&reply.output)).ok()
}

fn unconfirmed(job: &RemoteJob, reply: ToolResult) -> ToolResult {
    let id = &job.id;
    ToolResult {
        output: format!(
            "Remote operation is unconfirmed. Reconcile {id} with jobs status; do not repeat the workload.\n{}",
            reply.output
        ),
        ..failed_with(
            reply
                .error
                .unwrap_or_else(|| "SSH transport failed".to_owned()),
            json!({ "kind": "remote_job", "id": id, "state": "uncertain", "remote": job.target }),
        )
    }
}

fn report(job: &RemoteJob, state: &RemoteSnapshot) -> ToolResult {
    let exit = state
        .exit_code
        .map_or_else(String::new, |code| format!(", exit {code}"));
    let output = state.output.as_ref().map_or_else(String::new, |output| {
        format!(
            "\n\nstdout:\n{}\n\nstderr:\n{}",
            output.stdout, output.stderr
        )
    });
    ToolResult {
        ok: !matches!(state.status, RemoteStatus::Failed | RemoteStatus::Uncertain),
        error: state.error.clone().filter(|error| !error.is_empty()),
        ..succeeded(
            format!("{} {}{exit}{output}", job.id, state.status.as_str()),
            json!({ "kind": "remote_job", "job": job }),
        )
    }
}
