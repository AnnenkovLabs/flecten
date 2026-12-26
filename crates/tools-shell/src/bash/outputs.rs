//! Files a command was to make. Its exit status and these files are separate facts.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use fl_base::hash::hex;
use fl_base::{Abort, Error, Result};
use fl_events::ToolResult;
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRequest, ToolSafety};
use fl_ports::ToolContext;
use fl_tool_util::resolve_tool_path;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::support::with_data;

/// A file that must be there after the command.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExpectedOutput {
    pub path: String,
    #[serde(default)]
    pub min_bytes: u64,
    pub sha256: Option<String>,
}

#[derive(Serialize)]
struct VerifiedOutput {
    path: PathBuf,
    bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    sha256: Option<String>,
}

/// Looks for the expected files after a command that passed; one that is missing or different makes
/// the call fail.
pub(super) async fn verify_outputs(
    result: ToolResult,
    outputs: &[ExpectedOutput],
    cwd: &Path,
    context: &ToolContext,
) -> ToolResult {
    if !result.ok || outputs.is_empty() {
        return result;
    }
    let mut verified = Vec::with_capacity(outputs.len());
    let mut problem = None;
    for output in outputs {
        match verify(output, cwd, context).await {
            Ok(found) => verified.push(found),
            Err(error) => {
                problem = Some(error.message);
                break;
            }
        }
    }
    let result = with_data(result, "verifiedOutputs", json!(verified));
    let Some(problem) = problem else {
        return result;
    };
    ToolResult {
        ok: false,
        error: Some(format!(
            "Command exited successfully, but output verification failed: {problem}"
        )),
        ..with_data(result, "outputVerification", json!("failed"))
    }
}

async fn verify(
    output: &ExpectedOutput,
    cwd: &Path,
    context: &ToolContext,
) -> Result<VerifiedOutput> {
    context.signal.check()?;
    let name = &output.path;
    let path = resolve_tool_path(cwd, name);
    may_read(&path, cwd, context).await?;
    let info = tokio::fs::metadata(&path).await;
    let info = info.map_err(|error| Error::file("inspect", &path, error))?;
    if !info.is_file() {
        return Err(Error::invalid(format!("{name} is not a regular file")));
    }
    let (bytes, least) = (info.len(), output.min_bytes);
    if bytes < least {
        return Err(Error::invalid(format!(
            "{name} has {bytes} bytes; expected at least {least}"
        )));
    }
    let sha256 = match &output.sha256 {
        None => None,
        Some(expected) => {
            let (file, abort) = (path.clone(), context.signal.clone());
            let work = Box::new(move || file_sha256(&file, &abort));
            let found = fl_base::task::blocking("hash of an expected output", work).await?;
            if !found.eq_ignore_ascii_case(expected) {
                return Err(Error::invalid(format!("{name} SHA-256 does not match")));
            }
            Some(found)
        }
    };
    Ok(VerifiedOutput {
        path,
        bytes,
        sha256,
    })
}

async fn may_read(path: &Path, cwd: &Path, context: &ToolContext) -> Result<()> {
    if let Some(policy) = context.current_boundary().sandbox {
        let decision = policy.check_read(path).await;
        if !decision.allowed {
            return Err(Error::invalid(decision.reason));
        }
    }
    let Some(permissions) = &context.permissions else {
        return Ok(());
    };
    let cwd = cwd.to_string_lossy();
    let mut request = PermissionRequest::new(PermissionAction::Read, "bash", &cwd);
    request.path = Some(path.to_string_lossy().into_owned());
    request.session_id = Some(context.session_id.to_string());
    request.safety = Some(ToolSafety::Bounded);
    let decision = permissions.check(&request);
    if decision.policy == PermissionPolicy::Deny || decision.human_only {
        return Err(Error::invalid(decision.reason));
    }
    Ok(())
}

fn file_sha256(path: &Path, abort: &Abort) -> Result<String> {
    let failed = |error| Error::file("read", path, error);
    let mut file = File::open(path).map_err(failed)?;
    let mut hash = Sha256::new();
    let mut chunk = vec![0; 128 * 1024];
    loop {
        abort.check()?;
        match file.read(&mut chunk) {
            Ok(0) => return Ok(hex(&hash.finalize())),
            Ok(read) => hash.update(&chunk[..read]),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(failed(error)),
        }
    }
}
