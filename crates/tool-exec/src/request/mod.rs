//! What a call wants to do, as the permission rules see it.

mod action;
mod paths;
mod target;

use fl_base::json::JsonObject;
use fl_base::paths::is_inside;
use fl_base::{BoxFuture, Result};
use fl_events::ToolCall;
use fl_events::approval::ToolSafety;
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRequest, PermissionRisk};
use fl_ports::{Tool, ToolContext, ToolPermission, ToolSource};
use serde_json::Value;

use crate::paths::text;
use crate::shell_risk::shell_risks;

/// The command a shell request runs, or the text it types into a terminal.
pub(crate) fn shell_text<'a>(tool: &str, args: &'a JsonObject) -> Option<&'a str> {
    let types = matches!(tool, "terminal" | "bash")
        && args.get("op").and_then(Value::as_str) == Some("write");
    args.get(if types { "input" } else { "command" })?.as_str()
}

/// Describes a prepared call for the permission rules; `None` when it needs no permission. Fails
/// when its arguments cannot be understood, or when a path of it cannot be resolved.
///
/// Only a native, typed operation can count as bounded, never one that is known by its name alone.
pub fn permission_request<'a>(
    call: &'a ToolCall,
    tool: &'a dyn Tool,
    context: &'a ToolContext,
) -> BoxFuture<'a, Result<Option<PermissionRequest>>> {
    Box::pin(async move {
        let no_args = JsonObject::new();
        let args = call.args.as_object().unwrap_or(&no_args);
        let spec = tool.spec();
        let name = spec.name.as_str();
        let is_native = spec.source == ToolSource::Builtin;
        let is_protected = context.provider_protection.is_some();
        // A tool may state its own action and risk; a risk asks even where nothing else would.
        let declared = match tool.permission(&call.args) {
            declared if is_native => declared,
            _ => ToolPermission::Derived,
        };
        let risk = is_native.then(|| tool.risk(&call.args)).flatten();
        let action = match declared {
            _ if is_protected
                && ((is_native && name == "task") || spec.source == ToolSource::Module) =>
            {
                Some(PermissionAction::Skill)
            }
            ToolPermission::Action(action) => Some(action),
            ToolPermission::Free => None,
            ToolPermission::Derived => action::action_for(spec, args),
        };
        let Some(action) = action.or(risk.as_ref().map(|_| PermissionAction::Write)) else {
            return Ok(None);
        };

        let is_shell = action == PermissionAction::Shell;
        let command = shell_text(name, args);
        let folder = if is_native && is_shell {
            paths::shell_folder(name, args, context)
        } else {
            context.cwd.to_path_buf()
        };
        let named = if is_native {
            paths::call_paths(action, name, args, command, &folder, context)?
        } else {
            Vec::new()
        };
        let resources = paths::resources(&named)?;
        let is_known = declared != ToolPermission::Derived || action::is_known(name);
        let is_file_action = matches!(action, PermissionAction::Read | PermissionAction::Write);
        let is_bounded = ((is_native && is_known && is_file_action)
            || spec.source == ToolSource::Skill)
            && resources
                .iter()
                .all(|path| is_inside(&context.cwd, path, &context.authorized_external_paths));

        let mut request = PermissionRequest::new(action, name, &text(&folder));
        request.human_only = is_protected && (action != PermissionAction::Read || !is_native);
        request.session_id = Some(context.owner_session().to_owned());
        request.actor = context.permission_actor.as_deref().map(str::to_owned);
        request.args = Some(args.clone());
        request.safety = Some(if is_bounded {
            ToolSafety::Bounded
        } else {
            ToolSafety::Unbounded
        });
        request.says_read_only =
            action == PermissionAction::Mcp && (spec.read_only_hint || !spec.mutating);
        request.path = named.first().map(|first| text(&first.path));
        request.paths = resources.iter().map(|path| text(path)).collect();
        let why = args.get("why").and_then(Value::as_str);
        request.reason = why.filter(|why| !why.is_empty()).map(str::to_owned);
        request.target = target::target(name, args, action, command, &named);
        request.risks = risk
            .map(|risk| PermissionRisk {
                id: name.to_owned(),
                label: risk.label,
                detail: risk.detail,
            })
            .into_iter()
            .collect();
        if action::is_project_github(spec) {
            target::describe_github(&mut request, args);
        }
        if let Some(command) = command.filter(|_| is_shell) {
            let risks = shell_risks(command, &folder, context).await?;
            request.risks.extend(risks);
        }
        // Trust in a module covers exactly what its manifest declares; the hints of an MCP server
        // grant nothing. Denies and checkpoints for MCP stay in force, those of a parent included.
        if spec.source == ToolSource::Mcp && spec.trusted_read_only {
            let rules = context
                .permissions
                .as_ref()
                .map(|engine| engine.check(&request));
            if rules.is_none_or(|rules| rules.policy != PermissionPolicy::Deny && !rules.human_only)
            {
                request.action = PermissionAction::Read;
                request.safety = Some(ToolSafety::Bounded);
            }
        }
        Ok(Some(request))
    })
}
