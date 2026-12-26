//! Whether a call may run: the sandbox, the rules, hooks, an automatic review and the user.

use std::sync::Arc;

use fl_base::Abort;
use fl_events::ToolCall;
use fl_events::ToolResult;
use fl_events::approval::{
    ApprovalChoice, ApprovalOutcome, ApprovalPrompt, ApprovalResolver, PermissionAction,
    PermissionDecision, PermissionPolicy, PermissionRequest,
};
use fl_events::hooks::{HookInput, HookName, PermissionHookPayload};
use fl_ports::{EventSink, PermissionEngine, Tool, ToolContext};
use serde_json::{Value, json};

use crate::external::{
    directory_turn, external_directories, external_request, with_external_access,
};
use crate::hooks::Hooks;
use crate::paths::text;
use crate::recheck::{recheck, sandbox_refusal};
use crate::request::permission_request;
use crate::results::{denied, failed_with};
use crate::review::{PermissionReview, Reviewer, Verdict, review_permission};

/// What the check of a call needs beside its context.
#[derive(Clone)]
pub(crate) struct Gate {
    pub hooks: Hooks,
    pub reviewer: Reviewer,
    pub stop_signal: Option<Abort>,
    pub emit: EventSink,
}

/// Why a call may run or not.
#[derive(Default)]
pub(crate) struct Authorization {
    /// `None` when the call needs no permission.
    pub request: Option<PermissionRequest>,
    /// The result in place of the call when it may not run.
    pub refusal: Option<ToolResult>,
    /// What the user wrote with the approval.
    pub feedback: Option<String>,
    pub review: Option<PermissionReview>,
}

impl Authorization {
    fn refused(request: PermissionRequest, refusal: ToolResult) -> Self {
        Self {
            request: Some(request),
            refusal: Some(refusal),
            ..Self::default()
        }
    }
}

/// Asks for everything a call needs. Folders the user opens for it are added to `context`.
pub(crate) async fn authorize_call(
    call: &ToolCall,
    tool: &Arc<dyn Tool>,
    gate: &Gate,
    context: &mut ToolContext,
) -> Authorization {
    let invalid = |error: fl_base::Error| Authorization {
        refusal: Some(failed_with(
            error.message,
            json!({ "errorKind": "validation" }),
        )),
        ..Authorization::default()
    };
    let request = match permission_request(call, &**tool, context).await {
        Ok(Some(request)) => request,
        Ok(None) => return Authorization::default(),
        Err(error) => return invalid(error),
    };
    let directories = match external_directories(&request, context) {
        Ok(directories) => directories,
        Err(error) => {
            let reason = format!("Cannot verify external directory: {}", error.message);
            return Authorization::refused(request, denied(reason));
        }
    };
    // A folder cannot open what is protected in it, so that is checked before the user is asked.
    let mut opened = context.clone();
    opened.authorized_external_paths = Arc::new(directories.clone());
    if let Some(blocked) = sandbox_refusal(&request, &with_external_access(&opened)).await {
        return Authorization::refused(request, blocked);
    }
    let mut notes = Vec::new();
    for directory in directories {
        let question = external_request(&request, &directory);
        let Ok(_turn) = directory_turn(context, &directory).await else {
            let cancelled = denied("Tool call cancelled while checking permission");
            return Authorization::refused(request, cancelled);
        };
        let answer = gate.authorize(question, &call.id, context).await;
        if let Some(refusal) = answer.refusal {
            return Authorization::refused(request, refusal);
        }
        notes.extend(answer.feedback);
        let open = Arc::make_mut(&mut context.authorized_external_paths);
        if !open.contains(&directory) {
            open.push(directory);
        }
    }
    *context = with_external_access(context);
    match permission_request(call, &**tool, context).await {
        Ok(Some(request)) => {
            let mut answer = gate.authorize(request, &call.id, context).await;
            // What the user wrote while opening a folder is meant for the model as well.
            notes.extend(answer.feedback.take());
            answer.feedback = (!notes.is_empty()).then(|| notes.join("\n\n"));
            answer
        }
        Ok(None) => Authorization::default(),
        Err(error) => invalid(error),
    }
}

impl Gate {
    fn is_stopped(&self, context: &ToolContext) -> bool {
        context.signal.is_aborted() || self.stop_signal.as_ref().is_some_and(Abort::is_aborted)
    }

    async fn authorize(
        &self,
        request: PermissionRequest,
        call_id: &str,
        context: &ToolContext,
    ) -> Authorization {
        let mut review = None;
        let decided = self.decide(&request, call_id, context, &mut review).await;
        let (refusal, feedback) = match decided {
            Ok(feedback) => (None, feedback),
            Err(refusal) => (Some(*refusal), None),
        };
        Authorization {
            request: Some(request),
            refusal,
            feedback,
            review,
        }
    }

    /// Gives what the user wrote with an approval, or the refusal.
    async fn decide(
        &self,
        request: &PermissionRequest,
        call_id: &str,
        context: &ToolContext,
        review: &mut Option<PermissionReview>,
    ) -> Result<Option<String>, Box<ToolResult>> {
        let deny = |reason: &str| Err(Box::new(denied(reason)));
        if self.is_stopped(context) {
            return deny("Tool call cancelled while checking permission");
        }
        if request.action != PermissionAction::ExternalPath
            && let Some(blocked) = recheck(Some(request), context).await
        {
            return Err(Box::new(blocked));
        }
        let Some(engine) = &context.permissions else {
            if request.human_only {
                return deny("Provider protection requires a human approval channel");
            }
            return Ok(None);
        };
        self.ask_hooks(request, engine.check(request), context)
            .await?;
        if context.signal.is_aborted() {
            return deny("Tool call cancelled while checking permission");
        }
        // A hook may have changed the rules.
        if engine.check(request).review {
            let revision = engine.revision();
            let verdict = review_permission(request, &self.reviewer, context, &self.emit).await;
            let verdict = review.insert(verdict).verdict;
            if self.is_stopped(context) {
                return deny("Tool call cancelled during automatic permission review");
            }
            if revision != engine.revision() {
                return deny(
                    "Permission settings changed during automatic review. Request permission again.",
                );
            }
            if let Some(blocked) = recheck(Some(request), context).await {
                return Err(Box::new(blocked));
            }
            if verdict == Verdict::Allow && engine.check(request).review {
                return Ok(None);
            }
        }
        self.ask_user(request, call_id, context, engine).await
    }

    async fn ask_hooks(
        &self,
        request: &PermissionRequest,
        decision: PermissionDecision,
        context: &ToolContext,
    ) -> Result<(), Box<ToolResult>> {
        let input = HookInput {
            session_id: context.session_id.to_string(),
            cwd: text(&context.cwd),
            tool_name: Some(request.tool.clone()),
            tool_args: request.args.clone().map(Value::Object),
            permission: Some(PermissionHookPayload {
                action: request.action,
                policy: decision.policy,
                tool: Some(request.tool.clone()),
                target: request.target.clone().filter(|target| !target.is_empty()),
                reason: Some(decision.reason),
            }),
            ..HookInput::default()
        };
        let outcome = self
            .hooks
            .run(HookName::Permission, input, &context.signal)
            .await;
        if !outcome.blocked {
            return Ok(());
        }
        let reason = outcome.reason;
        let reason = reason.unwrap_or_else(|| "Permission hook denied the call".into());
        Err(Box::new(denied(reason)))
    }

    async fn ask_user(
        &self,
        request: &PermissionRequest,
        call_id: &str,
        context: &ToolContext,
        engine: &Arc<dyn PermissionEngine>,
    ) -> Result<Option<String>, Box<ToolResult>> {
        // Only somebody who waits may leave a request open.
        let decision = match &context.approvals {
            Some(_) => engine.decide(request),
            None => engine.check(request),
        };
        match decision.policy {
            PermissionPolicy::Deny => return Err(Box::new(denied(decision.reason))),
            PermissionPolicy::Ask => {}
            _ => return Ok(None),
        }
        let (Some(approvals), Some(id)) = (&context.approvals, decision.approval_id) else {
            let data = json!({
                "kind": "approval",
                "action": request.action,
                "tool": request.tool,
                "target": request.target.as_deref().unwrap_or_default(),
                "reason": decision.reason,
            });
            return Err(Box::new(failed_with(decision.reason, data)));
        };
        let prompt = ApprovalPrompt {
            id: id.clone(),
            request: request.clone(),
            reason: decision.reason.clone(),
            call_id: Some(call_id.to_owned()),
            human_only: decision.human_only,
        };
        let signals: Vec<Abort> = std::iter::once(&context.signal)
            .chain(&self.stop_signal)
            .cloned()
            .collect();
        let answer = approvals
            .wait(prompt, Abort::any(&signals), Some(engine.clone()))
            .await;
        let outcome = match answer {
            Ok(outcome) => outcome,
            Err(error) => {
                engine.cancel(&id);
                return Err(Box::new(denied(error.message)));
            }
        };
        if outcome.choice != ApprovalChoice::Deny {
            let by_user = outcome.by == ApprovalResolver::User;
            return Ok(outcome.feedback.filter(|_| by_user));
        }
        let data = json!({ "kind": "permission", "outcome": outcome.by, "approvalId": id });
        let reason = refusal_text(outcome, &decision.reason);
        Err(Box::new(failed_with(reason, data)))
    }
}

fn refusal_text(outcome: ApprovalOutcome, reason: &str) -> String {
    match outcome.by {
        ApprovalResolver::Timeout => format!(
            "Approval timed out; tool call denied. {reason} Choose a safer alternative or continue with another part of the task."
        ),
        ApprovalResolver::Aborted => "Run stopped while waiting for permission approval.".into(),
        ApprovalResolver::Policy => {
            format!("Permission policy changed; tool call denied. {reason}")
        }
        ApprovalResolver::Persistence => "Could not save permission rule; tool call was not executed. Fix the config write error or request one-time approval.".into(),
        by => {
            let feedback = outcome.feedback.filter(|_| by == ApprovalResolver::User);
            let feedback = feedback.map(|words| format!("\n\nUser feedback:\n{words}"));
            format!(
                "User denied this tool call. Do not work around this denial with another tool; only proceed with a substantially safer action. {reason}{}",
                feedback.unwrap_or_default()
            )
        }
    }
}
