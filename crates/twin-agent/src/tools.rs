//! The tools of Twin: those every agent has, confined to its workspace.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_policy::{WorkspacePolicy, WorkspacePolicyOptions};
use fl_ports::{
    ArgumentIssue, ExecutionBoundary, OsSandbox, SandboxPolicy, Tool, ToolContext, ToolSpec,
};
use serde_json::Value;

use crate::workspace::TwinWorkspace;

/// The general tools as the app makes them. Twin confines them itself.
#[derive(Clone)]
pub struct TwinToolSet {
    pub bash: Arc<dyn Tool>,
    pub read: Arc<dyn Tool>,
    pub media_read: Arc<dyn Tool>,
    pub grep: Arc<dyn Tool>,
    pub glob: Arc<dyn Tool>,
}

impl TwinToolSet {
    /// The tools for one workspace. A shell exists only where the system enforces the boundary;
    /// without it Twin keeps `read`, `grep` and `glob`.
    pub(crate) fn confined(&self, workspace: &TwinWorkspace) -> Vec<Arc<dyn Tool>> {
        let place = Place {
            cwd: workspace.cwd.as_path().into(),
            policy: Arc::new(file_policy(workspace)),
        };
        let file = |tool: &Arc<dyn Tool>, spec: ToolSpec| -> Arc<dyn Tool> {
            Arc::new(FileTool {
                spec,
                tool: tool.clone(),
                place: place.clone(),
            })
        };
        let read = file(&self.read, spec(&fl_base::schema!("tools/read.twin.json")));
        let recording = file(&self.media_read, self.media_read.spec().clone());
        match &workspace.sandbox {
            Some(sandbox) => {
                let shell = Shell {
                    spec: spec(&fl_base::schema!("tools/bash.twin.json")),
                    tool: self.bash.clone(),
                    workspace: workspace.clone(),
                    sandbox: sandbox.clone(),
                };
                vec![Arc::new(shell), read, recording]
            }
            None => vec![
                read,
                recording,
                file(&self.grep, self.grep.spec().clone()),
                file(&self.glob, self.glob.spec().clone()),
            ],
        }
    }
}

fn spec(text: &str) -> ToolSpec {
    // The schemas ship with the program; a broken one is found by the tests.
    ToolSpec::parse(text).unwrap_or_else(|error| panic!("Invalid tool schema: {error}"))
}

fn file_policy(workspace: &TwinWorkspace) -> WorkspacePolicy {
    let denied = workspace.denied.iter();
    WorkspacePolicy::new(WorkspacePolicyOptions {
        workspace_root: workspace.cwd.clone(),
        external_paths: workspace
            .roots
            .iter()
            .chain([&workspace.desk])
            .cloned()
            .collect(),
        read_deny_prefixes: denied
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
        ..WorkspacePolicyOptions::default()
    })
}

fn from_file(reference: &str) -> Provenance {
    Provenance {
        source: UntrustedSource::File,
        reference: Some(reference.to_owned()),
    }
}

#[derive(Clone)]
struct Place {
    cwd: Arc<Path>,
    policy: Arc<dyn SandboxPolicy>,
}

/// `read`, `grep` or `glob` inside the readable roots.
struct FileTool {
    spec: ToolSpec,
    tool: Arc<dyn Tool>,
    place: Place,
}

impl Tool for FileTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn refine(&self, args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        self.tool.refine(args)
    }

    fn timeout(&self, args: &Value, context: &ToolContext) -> Option<Duration> {
        self.tool.timeout(args, context)
    }

    fn provenance(&self, args: &Value) -> Option<Provenance> {
        // The names a search for files gives are no text of anybody.
        let path = || args.get("path").and_then(Value::as_str).unwrap_or(".");
        (self.spec.name != "glob").then(|| from_file(path()))
    }

    fn execute(
        &self,
        args: Value,
        mut context: ToolContext,
    ) -> BoxFuture<'static, Result<ToolResult>> {
        let Place { cwd, policy } = self.place.clone();
        let tool = self.tool.clone();
        Box::pin(async move {
            let path = args.get("path").and_then(Value::as_str);
            let path = path.map_or_else(|| cwd.to_path_buf(), PathBuf::from);
            let check = policy.check_read(&path).await;
            if !check.allowed {
                return Ok(ToolResult {
                    error: Some(check.reason),
                    ..ToolResult::default()
                });
            }
            context.cwd = cwd;
            // A search walks into folders, so it needs the policy for everything it finds.
            context.boundary = ExecutionBoundary {
                sandbox: Some(policy),
                os_sandbox: None,
            };
            context.security = None;
            tool.execute(args, context).await
        })
    }
}

/// `bash` behind the sandbox of the system.
struct Shell {
    spec: ToolSpec,
    tool: Arc<dyn Tool>,
    workspace: TwinWorkspace,
    sandbox: Arc<OsSandbox>,
}

impl Tool for Shell {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn refine(&self, args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        self.tool.refine(args)
    }

    fn timeout(&self, args: &Value, context: &ToolContext) -> Option<Duration> {
        self.tool.timeout(args, context)
    }

    fn provenance(&self, _: &Value) -> Option<Provenance> {
        Some(from_file("shell"))
    }

    fn execute(
        &self,
        args: Value,
        mut context: ToolContext,
    ) -> BoxFuture<'static, Result<ToolResult>> {
        context.cwd = self.workspace.cwd.as_path().into();
        let env = Arc::make_mut(&mut context.env);
        env.extend(self.workspace.env.clone());
        context.scratch_dir = Some(self.workspace.scratch().into());
        // The boundary is that of the workspace alone: no approval or grant can widen it.
        context.boundary = ExecutionBoundary {
            sandbox: None,
            os_sandbox: Some(self.sandbox.clone()),
        };
        context.security = None;
        self.tool.execute(args, context)
    }
}

#[cfg(test)]
mod tests;
