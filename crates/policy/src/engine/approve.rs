//! What an answer of the user to a waiting request does.

use fl_base::Abort;
use fl_base::time::now_ms;
use fl_events::approval::{
    ApprovalChoice, PermissionAction, PermissionPolicy, PermissionRequest, PermissionRule,
};
use fl_ports::{ApprovalDecision, PendingApproval, PermissionEngine};

use super::{RuleEngine, grant_label, permission_request_key};

impl RuleEngine {
    pub(super) fn answer(
        &self,
        id: &str,
        choice: ApprovalChoice,
        feedback: Option<&str>,
    ) -> Option<ApprovalDecision> {
        let approval = {
            let mut state = self.state();
            let at = state
                .pending
                .iter()
                .position(|approval| approval.id == id)?;
            state.pending.remove(at)
        };
        let request = &approval.request;
        // The rules may have changed while the request waited.
        let current = self.check(request);
        let lasts = matches!(
            choice,
            ApprovalChoice::AllowSession | ApprovalChoice::AllowAlways
        );
        let choice = if current.policy == PermissionPolicy::Deny {
            ApprovalChoice::Deny
        } else if lasts && (approval.human_only || current.human_only) {
            ApprovalChoice::AllowOnce
        } else {
            choice
        };
        let mut persistence = None;
        match choice {
            ApprovalChoice::AllowSession => self.grant(request),
            ApprovalChoice::AllowAlways => {
                let rules = lasting_rules(&approval);
                if self.0.remember.is_none() && self.0.parent.is_none() {
                    std::sync::Arc::make_mut(&mut self.state().rules).extend(rules);
                    self.notify();
                } else {
                    persistence = Some(self.save(id, rules, Abort::new()));
                }
            }
            ApprovalChoice::AllowOnce | ApprovalChoice::Deny => {}
        }
        Some(ApprovalDecision {
            id: approval.id,
            request: approval.request,
            choice,
            created_at: approval.created_at,
            resolved_at: now_ms(),
            stale: false,
            feedback: feedback.map(str::to_owned),
            persistence,
        })
    }
}

/// The rule that allows a request from now on, and one more for each risk that asked.
fn lasting_rules(approval: &PendingApproval) -> Vec<PermissionRule> {
    let request = &approval.request;
    let allow = PermissionRule::new(request.action, PermissionPolicy::Allow);
    let rule = match folder(request) {
        Some(path) => PermissionRule {
            path_prefix: Some(path.to_owned()),
            note: Some("Directory access approved by the user".into()),
            ..allow
        },
        None => PermissionRule {
            tool: Some(request.tool.clone()),
            request_key: Some(permission_request_key(request)),
            target: Some(grant_label(request)),
            cwd: Some(request.cwd.clone()),
            note: Some("Exact operation approved by the user".into()),
            ..allow
        },
    };
    let risks = approval.asked_risks.iter();
    let risks = risks.map(|risk| PermissionRule {
        risk: Some(risk.clone()),
        ..rule.clone()
    });
    let risks: Vec<_> = risks.collect();
    std::iter::once(rule).chain(risks).collect()
}

/// The folder outside the project that a request asks for.
pub(super) fn folder(request: &PermissionRequest) -> Option<&str> {
    let path = request.path.as_deref().filter(|path| !path.is_empty());
    path.filter(|_| request.action == PermissionAction::ExternalPath)
}
