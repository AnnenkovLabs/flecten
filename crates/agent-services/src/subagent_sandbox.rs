//! The git worktree a subagent works in when it must not touch the checkout.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_app_config::{SandboxSession, sandbox_section, sandbox_session};
use fl_base::json::{self, stringify};
use fl_base::{BoxFuture, Result};
use fl_config::HarnessConfig;
use fl_events::subagent::{SubagentChildResult, SubagentSpec};
use fl_exec::sandbox::{
    NewSandbox, SandboxFinish, SandboxManager, SandboxManagerOptions, SandboxOwner,
    SandboxOwnerKind,
};
use fl_ports::{Checkpoints, ExecutionBoundary, ShellCheckpoints, SubagentChildRequest};
use serde_json::Value;

const WRITING_TOOLS: [&str; 6] = [
    "write",
    "edit",
    "apply_patch",
    "notebook_edit",
    "bash",
    "terminal",
];

/// The folder a child session works in, when it is not the folder of the project.
#[derive(Clone)]
pub struct ChildFolder {
    pub cwd: PathBuf,
    pub checkpoints: Option<Arc<dyn Checkpoints>>,
    pub shell_checkpoints: Option<Arc<dyn ShellCheckpoints>>,
    pub boundary: ExecutionBoundary,
    pub env: Arc<BTreeMap<String, String>>,
}

/// A child of a session that works in a sandbox works there too, inside the same boundary.
pub fn inherited_folder(request: &SubagentChildRequest, project: &Path) -> Option<ChildFolder> {
    let parent = request
        .parent_folder
        .as_ref()
        .filter(|parent| parent.cwd != project)?;
    Some(ChildFolder {
        cwd: parent.cwd.clone(),
        checkpoints: parent.checkpoints.clone(),
        shell_checkpoints: parent.shell_checkpoints.clone(),
        boundary: parent
            .security
            .as_ref()
            .map(|security| security())
            .unwrap_or_default(),
        env: parent.env.clone(),
    })
}

/// A subagent works in its own worktree when its definition says so, or when the project
/// isolates every subagent that can write.
pub fn wants_isolation(spec: &SubagentSpec, config: &HarnessConfig) -> bool {
    spec.isolated
        || (config
            .sandboxes
            .as_ref()
            .is_some_and(|sandboxes| sandboxes.subagents)
            && spec
                .allowed_tools
                .iter()
                .any(|tool| WRITING_TOOLS.contains(&tool.as_str())))
}

/// The sandbox of one subagent run.
pub struct SubagentIsolation {
    pub folder: ChildFolder,
    /// Prompt section that tells the child where it works.
    pub section: String,
    manager: SandboxManager,
    session: SandboxSession,
    id: String,
    branch: String,
    path: String,
    agent: String,
}

/// Cuts a sandbox for a subagent from the commit the folder of its parent is on.
pub fn isolate_subagent(
    cwd: PathBuf,
    config: Arc<HarnessConfig>,
    trusted: bool,
    spec: &SubagentSpec,
) -> BoxFuture<'static, Result<SubagentIsolation>> {
    let (agent, label) = (spec.id.clone(), spec.name.clone());
    Box::pin(async move {
        let manager = SandboxManager::new(SandboxManagerOptions {
            project: cwd,
            root: config
                .sandboxes
                .as_ref()
                .and_then(|sandboxes| sandboxes.root.as_ref())
                .map(PathBuf::from),
            ports: None,
            trusted: Some(Arc::new(move || trusted)),
        });
        let owner = SandboxOwner {
            kind: SandboxOwnerKind::Subagent,
            label,
            session_id: None,
        };
        let record = manager.create(NewSandbox::new(owner)).await?.record;
        let session = sandbox_session(&record, &config);
        // Without checkpoints the child still works; its edits cannot be undone one by one.
        let _ = session.checkpoints.init().await;
        let folder = ChildFolder {
            cwd: session.cwd.clone(),
            checkpoints: Some(Arc::new(session.checkpoints.clone())),
            shell_checkpoints: session
                .shell_checkpoints
                .clone()
                .map(|service| service as Arc<dyn ShellCheckpoints>),
            boundary: (session.security())(),
            env: Arc::new(session.env.clone()),
        };
        let section = format!(
            "{}\nWhen you finish, everything you changed is committed on the branch for you.",
            sandbox_section(&record)
        );
        Ok(SubagentIsolation {
            folder,
            section,
            manager,
            session,
            id: record.id,
            branch: record.branch,
            path: record.path,
            agent,
        })
    })
}

impl SubagentIsolation {
    /// Ends the sandbox: an unchanged one disappears, otherwise the note says where the work is.
    pub fn finish(self) -> BoxFuture<'static, Result<Option<String>>> {
        Box::pin(async move {
            // Indexing for shell snapshots runs git inside the worktree; it ends before removal.
            if let Some(snapshots) = &self.session.shell_checkpoints {
                let _ = snapshots.ready().await;
            }
            let message = format!("flecten({}): sandbox {}", self.agent, self.id);
            let status = match self.manager.finish(&self.id, &message).await {
                Ok(SandboxFinish::Kept { status, .. }) => status,
                Ok(_) => return Ok(None),
                // The report of the child is worth more than this failure.
                Err(error) => {
                    return Ok(Some(format!(
                        "Sandbox {} could not be finished: {}. Its work is in {}.",
                        self.id, error.message, self.path
                    )));
                }
            };
            let (id, branch) = (&self.id, &self.branch);
            let ignored = match status.ignored {
                0 => String::new(),
                count => format!(
                    " {count} written file(s) are ignored by git, so they are on no branch: read them in the worktree."
                ),
            };
            Ok(Some(format!(
                "Sandbox {id}: {} file(s) changed (+{} -{}), {} commit(s) on branch {branch}, worktree {}. The main checkout is untouched. Bring the work in with `git merge --squash {branch}` or a cherry-pick, and check the result there.{ignored}",
                status.files, status.insertions, status.deletions, status.commits, self.path
            )))
        })
    }
}

/// Adds where the sandboxed work is to the report of the child, keeping the report valid JSON.
pub fn note_sandbox(mut result: SubagentChildResult, note: Option<&str>) -> SubagentChildResult {
    let Some(note) = note else { return result };
    let mut report = json::parse(&result.text).ok();
    let summary = report
        .as_mut()
        .and_then(Value::as_object_mut)
        .and_then(|report| report.get_mut("summary"));
    if let Some(Value::String(summary)) = summary {
        summary.push_str("\n\n");
        summary.push_str(note);
        result.text = report.as_ref().map(stringify).unwrap_or_default();
    } else if result.text.is_empty() {
        result.text = note.to_owned();
    } else {
        result.text = format!("{}\n\n{note}", result.text);
    }
    result
}
