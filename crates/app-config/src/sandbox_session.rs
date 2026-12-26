use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_checkpoints::{CheckpointStore, ShellCheckpointService};
use fl_config::{CheckpointsConfig, HarnessConfig, PermissionsConfig, SandboxConfig};
use fl_exec::sandbox::{
    PORT_BLOCK, SandboxManager, SandboxManagerOptions, SandboxOwnerKind, SandboxRecord,
    sandbox_environment,
};
use fl_ports::{BoundarySource, ExecutionBoundary, OsSandbox, SandboxPolicy};

use crate::{os_sandbox_for, sandbox_for, shell_checkpoints_for};

/// Everything of a session that is bound to the folder it works in.
pub struct SandboxSession {
    pub cwd: PathBuf,
    pub checkpoints: CheckpointStore,
    pub shell_checkpoints: Option<Arc<ShellCheckpointService>>,
    pub sandbox: Option<Arc<dyn SandboxPolicy>>,
    pub os_sandbox: Option<Arc<OsSandbox>>,
    /// What commands started in the sandbox find: its ports and its folders.
    pub env: BTreeMap<String, String>,
}

impl SandboxSession {
    /// The boundary of the session for its tools.
    pub fn security(&self) -> BoundarySource {
        let (sandbox, os_sandbox) = (self.sandbox.clone(), self.os_sandbox.clone());
        Arc::new(move || ExecutionBoundary {
            sandbox: sandbox.clone(),
            os_sandbox: os_sandbox.clone(),
        })
    }
}

/// Binds a session to a sandbox. File checkpoints and shell snapshots are made inside the
/// worktree, so undoing the work of one sandbox never touches another or the checkout. Must be
/// called inside a tokio runtime.
pub fn sandbox_session(record: &SandboxRecord, config: &HarnessConfig) -> SandboxSession {
    let cwd = PathBuf::from(&record.path);
    let checkpoints = CheckpointStore::new(&cwd, None);
    // git inside the worktree writes its index and objects to the shared git directory.
    let os_sandbox = os_sandbox_for(config, &cwd).map(|mut os| {
        os.writable_paths.push(PathBuf::from(&record.common_dir));
        Arc::new(os)
    });
    SandboxSession {
        shell_checkpoints: shell_checkpoints_for(&cwd, config, &checkpoints),
        sandbox: sandbox_for(config, &cwd),
        os_sandbox,
        env: sandbox_environment(record),
        checkpoints,
        cwd,
    }
}

/// Prompt section that tells a model it works in a sandbox, and which ports are its own.
pub fn sandbox_section(record: &SandboxRecord) -> String {
    let base: String = record.base.chars().take(12).collect();
    let owner = if record.owner.kind == SandboxOwnerKind::Chat {
        "The branch belongs to this chat. Commit your work here, and push it and open its pull request when the user wants it on GitHub. The main checkout and its branches are the user's."
    } else {
        "Your work stays on this branch: the agent that started you brings it in."
    };
    format!(
        "# Sandbox\n\nYou work in an isolated git worktree of the project: `{}`, branch `{}`, cut from commit {base}. Uncommitted changes of the main checkout are not here. Use paths relative to the working directory.\nPorts {}-{} are reserved for you: start a dev server on {}.\n{owner}",
        record.path,
        record.branch,
        record.port,
        record.port.saturating_add(PORT_BLOCK - 1),
        record.port,
    )
}

#[derive(PartialEq)]
struct Key {
    record: String,
    sandbox: SandboxConfig,
    checkpoints: CheckpointsConfig,
    permissions: PermissionsConfig,
}

struct Scope {
    project: PathBuf,
    key: Key,
    session: Arc<SandboxSession>,
}

/// Bound sessions of open chats; a settings change that matters builds a new one.
#[derive(Default)]
pub struct ChatSandboxes {
    scopes: Mutex<HashMap<String, Scope>>,
}

impl ChatSandboxes {
    fn scopes(&self) -> MutexGuard<'_, HashMap<String, Scope>> {
        self.scopes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The sandbox a chat works in: both of its roles read, write and run commands in the
    /// worktree. `None` for a chat without one, or when the worktree is gone.
    pub async fn scope(
        &self,
        project: &Path,
        session_id: &str,
        config: &HarnessConfig,
    ) -> Option<Arc<SandboxSession>> {
        let manager = SandboxManager::new(SandboxManagerOptions {
            project: project.to_owned(),
            root: None,
            ports: None,
            trusted: None,
        });
        let Some(record) = manager.for_session(session_id) else {
            self.scopes().remove(session_id);
            return None;
        };
        let key = Key {
            record: record.id.clone(),
            sandbox: config.sandbox.clone(),
            checkpoints: config.checkpoints,
            permissions: config.permissions.clone(),
        };
        if let Some(known) = self.scopes().get(session_id)
            && known.key == key
        {
            return Some(known.session.clone());
        }
        let session = Arc::new(sandbox_session(&record, config));
        // Without its folders the first checkpoint reports the reason.
        session.checkpoints.init().await.ok();
        let scope = Scope {
            project: project.to_owned(),
            key,
            session: session.clone(),
        };
        self.scopes().insert(session_id.to_owned(), scope);
        Some(session)
    }

    /// Waits for the indexing of the sandbox `id`: on Windows its git process holds the
    /// worktree open until it exits.
    pub async fn settle(&self, project: &Path, id: &str) {
        let waiting: Vec<_> = self
            .scopes()
            .values()
            .filter(|scope| {
                scope.project == project
                    && scope
                        .session
                        .env
                        .get("FLECTEN_SANDBOX")
                        .is_some_and(|s| s == id)
            })
            .filter_map(|scope| scope.session.shell_checkpoints.clone())
            .collect();
        for service in waiting {
            service.ready().await;
        }
    }
}
