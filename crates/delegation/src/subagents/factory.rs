//! Puts the subagents of a workspace together and binds them to the rights of a tool call.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use fl_base::{Error, Result};
use fl_events::subagent::SubagentSpec;
use fl_ports::{
    ParentFolder, SubagentChildRequest, SubagentChildRunner, SubagentInvocation,
    SubagentRunnerFactory, ToolContext, ToolRegistry,
};

use super::builtin::builtin_specs_for;
use super::definitions::{BrokenDefinition, load_subagent_definitions};
use super::registry::{SubagentRegistry, merge_subagent_specs};
use super::runner::{RegistryRunner, names_or_none};

/// What the subagents of a workspace are made of.
#[derive(Clone)]
pub struct CreateSubagentRuntimeOptions {
    /// The kinds to start from, instead of the built-in ones.
    pub specs: Option<Vec<SubagentSpec>>,
    pub definitions: Vec<SubagentSpec>,
    /// Folders with definition files; one that does not exist is empty.
    pub directories: Vec<PathBuf>,
    pub run_child: SubagentChildRunner,
    /// Checks the names of tools, and what the parent of a run may use.
    pub tools: Option<Arc<dyn ToolRegistry>>,
}

/// The subagents of a workspace.
#[derive(Clone)]
pub struct SubagentRuntime {
    pub registry: Arc<SubagentRegistry>,
    pub runner: RegistryRunner,
    pub factory: SubagentRunnerFactory,
}

/// Reads the definitions and checks every kind. Blocks for the files.
pub fn create_subagent_runtime(options: CreateSubagentRuntimeOptions) -> Result<SubagentRuntime> {
    let CreateSubagentRuntimeOptions {
        specs,
        mut definitions,
        directories,
        run_child,
        tools,
    } = options;
    let found = load_subagent_definitions(&directories)?;
    let mut broken = found.broken;
    let known: Option<Vec<String>> = tools.as_ref().map(|tools| {
        let tools = tools.list();
        tools.iter().map(|tool| tool.spec().name.clone()).collect()
    });
    for spec in found.specs {
        match check_tools(std::slice::from_ref(&spec), known.as_deref()) {
            Ok(()) => definitions.push(spec),
            Err(error) => broken.push(BrokenDefinition {
                path: spec.source_path.unwrap_or_default(),
                id: spec.id,
                message: error.message,
            }),
        }
    }
    let mut specs = specs.unwrap_or_else(|| builtin_specs_for(known.as_deref()));
    // A broken override never falls back to the kind it replaces, which may have more rights.
    specs.retain(|spec| !broken.iter().any(|file| file.id == spec.id));
    let specs = merge_subagent_specs(specs, definitions)?;
    check_tools(&specs, known.as_deref())?;
    let mut registry = SubagentRegistry::new(specs)?;
    registry.broken = broken;
    let registry = Arc::new(registry);
    let runner = RegistryRunner::new(registry.clone());
    let bound = Arc::new(runner.clone());
    let factory: SubagentRunnerFactory = Arc::new(move |context| {
        let (run_child, tools, parent) = (run_child.clone(), tools.clone(), context.clone());
        SubagentInvocation {
            runner: bound.clone(),
            run_child: Arc::new(move |request| {
                run_child(with_parent_rights(request, &parent, tools.as_ref()))
            }),
            signal: Some(context.signal.clone()),
        }
    });
    Ok(SubagentRuntime {
        registry,
        runner,
        factory,
    })
}

/// A subagent asks and works with what the parent has, never with more.
fn with_parent_rights(
    request: SubagentChildRequest,
    parent: &ToolContext,
    tools: Option<&Arc<dyn ToolRegistry>>,
) -> SubagentChildRequest {
    let asks = parent.approvals.is_some();
    let authorize = tools.cloned().zip(Some(parent.clone()));
    SubagentChildRequest {
        parent_permissions: parent.permissions.clone().or(request.parent_permissions),
        permission_intent: parent
            .permission_intent
            .clone()
            .or(request.permission_intent),
        parent_approvals: parent.approvals.clone().or(request.parent_approvals),
        approval_session_id: if asks {
            Some(parent.owner_session().to_owned())
        } else {
            request.approval_session_id
        },
        parent_folder: Some(ParentFolder {
            cwd: parent.cwd.to_path_buf(),
            checkpoints: parent.checkpoints.clone(),
            shell_checkpoints: parent.shell_checkpoints.clone(),
            security: parent.security.clone(),
            env: parent.env.clone(),
        }),
        parent_authorize: Some(Arc::new(move |name| {
            authorize
                .as_ref()
                .and_then(|(tools, parent)| tools.authorize(name, parent))
        })),
        ..request
    }
}

fn check_tools(specs: &[SubagentSpec], known: Option<&[String]>) -> Result<()> {
    for spec in specs {
        let mut seen = HashSet::new();
        for name in &spec.allowed_tools {
            if !seen.insert(name) {
                return Err(Error::invalid(format!(
                    "subagent \"{}\" lists tool \"{name}\" more than once.",
                    spec.id
                )));
            }
            if let Some(known) = known.filter(|known| !known.contains(name)) {
                return Err(Error::invalid(format!(
                    "subagent \"{}\" allows unknown tool \"{name}\". Available tools: {}.",
                    spec.id,
                    names_or_none(known)
                )));
            }
        }
    }
    Ok(())
}
