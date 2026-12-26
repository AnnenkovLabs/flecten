//! What the rules say about a request.

use std::sync::Arc;

use fl_base::hash::new_id;
use fl_base::time::now_ms;
use fl_events::approval::{
    PermissionAction, PermissionDecision, PermissionPolicy, PermissionRequest, PermissionRisk,
    PermissionRule, ToolSafety,
};
use fl_ports::{LinesPolicy, PendingApproval, PermissionEngine};

use super::RuleEngine;
use super::rules::{
    Resource, Subject, decision, has_scoped_permit, is_checkpoint, resolve, specificity, strictness,
};

/// A decision and what of the request led to it.
pub(super) struct Evaluation {
    pub decision: PermissionDecision,
    /// False when only risks asked.
    asks_action: bool,
    asked_risks: Vec<String>,
}

impl From<PermissionDecision> for Evaluation {
    fn from(decision: PermissionDecision) -> Self {
        Self {
            decision,
            asks_action: false,
            asked_risks: Vec::new(),
        }
    }
}

/// The rules at one moment, so that no lock is held while others are asked.
struct Snapshot {
    rules: Arc<Vec<PermissionRule>>,
    /// Rules of a line, and folders granted for the session here or above.
    session_rules: Vec<PermissionRule>,
    destructive: PermissionPolicy,
    lines: Option<Arc<dyn LinesPolicy>>,
    has_full_access: bool,
}

impl RuleEngine {
    pub(super) fn evaluate(&self, request: &PermissionRequest) -> Evaluation {
        let inherited = self.0.parent.as_ref().map(|parent| parent.check(request));
        if let Some(denied) = inherited
            .as_ref()
            .filter(|above| above.policy == PermissionPolicy::Deny)
        {
            return deny(format!("Parent permission: {}", denied.reason)).into();
        }
        let subject = Subject::new(request);
        let rules = self.snapshot(request);
        let resources: Vec<Resource> = if request.paths.is_empty() {
            vec![Resource::new(request.path.as_deref(), &request.cwd)]
        } else {
            request
                .paths
                .iter()
                .map(|path| Resource::new(Some(path), &request.cwd))
                .collect()
        };
        let names = request.paths.iter().map(String::as_str).map(Some);
        let names = names.chain(
            [request.path.as_deref()]
                .into_iter()
                .filter(|_| request.paths.is_empty()),
        );
        let actions: Vec<_> = resources
            .iter()
            .zip(names)
            .map(|(resource, name)| rules.action(&subject, resource, name))
            .collect();
        if let Some(denied) = actions
            .iter()
            .find(|entry| entry.policy == PermissionPolicy::Deny)
        {
            return denied.clone().into();
        }
        let risks: Vec<_> = request
            .risks
            .iter()
            .map(|risk| (risk, rules.risk(&subject, &risk.id, &resources)))
            .collect();
        if let Some((risk, _)) = risks
            .iter()
            .find(|(_, (policy, _))| *policy == PermissionPolicy::Deny)
        {
            return deny(format!("{}: denied by rule. {}", risk.label, risk.detail)).into();
        }
        let human_only = inherited.as_ref().is_some_and(|above| above.human_only)
            || actions.iter().any(|entry| entry.human_only)
            || risks.iter().any(|(_, (_, human_only))| *human_only);
        let asked_above = inherited.filter(|above| above.policy == PermissionPolicy::Ask);
        if asked_above.is_none() && !human_only && self.is_granted(&subject) {
            let reason = "Exact operation approved by the user for this session.";
            return decision(PermissionPolicy::Allow, reason.into()).into();
        }
        let strictest = strictest(&actions);
        let asked_risks: Vec<_> = risks
            .into_iter()
            .filter(|(_, (policy, _))| *policy == PermissionPolicy::Ask)
            .map(|(risk, _)| risk)
            .collect();
        let asks_action = strictest.policy == PermissionPolicy::Ask || asked_above.is_some();
        if !asks_action && asked_risks.is_empty() {
            return strictest.into();
        }
        let asks = actions
            .iter()
            .filter(|entry| entry.policy == PermissionPolicy::Ask);
        let review = !human_only
            && asked_risks.is_empty()
            && asks.chain(&asked_above).all(|entry| entry.review);
        let action_reason = match &asked_above {
            Some(above) => Some(format!("Parent permission: {}", above.reason)),
            None => asks_action.then_some(strictest.reason),
        };
        let reason = reasons(action_reason, &asked_risks);
        let ask = decision(PermissionPolicy::Ask, reason);
        Evaluation {
            decision: PermissionDecision {
                review,
                human_only,
                ..ask
            },
            asks_action,
            asked_risks: asked_risks
                .into_iter()
                .map(|risk| risk.id.clone())
                .collect(),
        }
    }

    /// `evaluate`; an ask waits for its answer.
    pub(super) fn ask(&self, request: &PermissionRequest) -> PermissionDecision {
        let Evaluation {
            mut decision,
            asks_action,
            asked_risks,
        } = self.evaluate(request);
        if decision.policy == PermissionPolicy::Ask {
            let id = new_id("approval");
            decision.approval_id = Some(id.clone());
            self.state().pending.push(PendingApproval {
                id,
                created_at: now_ms(),
                request: request.clone(),
                asked_risks,
                asked_action: asks_action,
                reason: Some(decision.reason.clone()),
                human_only: decision.human_only,
            });
        }
        decision
    }

    pub(super) fn denies_all(&self, action: PermissionAction, tool: &str, cwd: &str) -> bool {
        if self
            .0
            .parent
            .as_ref()
            .is_some_and(|parent| parent.is_unconditionally_denied(action, tool, cwd))
        {
            return true;
        }
        let request = PermissionRequest {
            safety: Some(ToolSafety::Unbounded),
            ..PermissionRequest::new(action, tool, cwd)
        };
        let rules = self.snapshot(&request);
        let own = rules.action(&Subject::new(&request), &Resource::new(None, cwd), None);
        own.policy == PermissionPolicy::Deny && !has_scoped_permit(&rules.rules, action, tool, cwd)
    }

    pub(super) fn has_full_access(&self) -> bool {
        if let Some(parent) = &self.0.parent {
            return parent.authority().full_access();
        }
        let (rules, destructive) = {
            let state = self.state();
            (state.rules.clone(), state.destructive)
        };
        let mut baseline = rules.iter().filter(|rule| rule.baseline).peekable();
        destructive == Some(PermissionPolicy::Allow)
            && baseline.peek().is_some()
            && baseline.all(|rule| rule.policy == PermissionPolicy::Allow)
    }

    fn is_granted(&self, subject: &Subject) -> bool {
        let Some(session_id) = &subject.request.session_id else {
            return false;
        };
        let key = subject.key();
        self.state()
            .session_grants
            .get(session_id)
            .is_some_and(|grants| grants.contains(key))
    }

    fn snapshot(&self, request: &PermissionRequest) -> Snapshot {
        let session_id = request.session_id.as_deref();
        let line = self.lines_policy(session_id);
        let mut session_rules = line.map(|line| line.rules()).unwrap_or_default();
        let (rules, destructive, lines) = {
            let state = self.state();
            let granted = state.directory_grants.get(session_id.unwrap_or_default());
            session_rules.extend(granted.into_iter().flatten().cloned());
            (state.rules.clone(), state.destructive, state.lines.clone())
        };
        if let Some(parent) = self
            .0
            .parent
            .as_ref()
            .filter(|_| request.action == PermissionAction::ExternalPath)
        {
            let shared = parent
                .authority()
                .shared_directory_rules(session_id.unwrap_or_default());
            session_rules.extend(shared);
        }
        Snapshot {
            rules,
            session_rules,
            destructive: self.destructive_or_default(destructive),
            lines: lines.filter(|lines| lines.owns(session_id)),
            has_full_access: request.human_only && self.has_full_access(),
        }
    }
}

impl Snapshot {
    fn action(
        &self,
        subject: &Subject,
        resource: &Resource,
        name: Option<&str>,
    ) -> PermissionDecision {
        let request = subject.request;
        if let (Some(lines), Some(name)) = (&self.lines, name.filter(|name| !name.is_empty()))
            && let Some(refused) = lines.refuse(request, std::path::Path::new(name))
        {
            return refused;
        }
        let rules = self
            .rules
            .iter()
            .chain(&self.session_rules)
            .filter(|rule| rule.risk.is_none());
        let matches = match matching(rules, subject, resource) {
            Ok(matches) => matches,
            Err(error) => return unverified(request, &error),
        };
        // Full access answers provider protection, but never a background desktop request.
        let human_only = request.human_only && !(self.has_full_access && request.tool != "desktop");
        resolve(&matches, request, human_only)
    }

    /// The policy of a risk over all resources, and whether only a human may answer it.
    fn risk(
        &self,
        subject: &Subject,
        risk: &str,
        resources: &[Resource],
    ) -> (PermissionPolicy, bool) {
        let policies = resources.iter().map(|resource| {
            let rules = self
                .rules
                .iter()
                .filter(|rule| rule.risk.as_deref() == Some(risk));
            let Ok(matches) = matching(rules, subject, resource) else {
                return (PermissionPolicy::Deny, false);
            };
            if matches
                .iter()
                .any(|rule| rule.policy == PermissionPolicy::Deny)
            {
                return (PermissionPolicy::Deny, false);
            }
            if matches.iter().any(|rule| is_checkpoint(rule)) {
                return (PermissionPolicy::Ask, true);
            }
            let narrowest = matches
                .iter()
                .max_by_key(|rule| (specificity(rule), strictness(rule.policy)));
            (
                narrowest.map_or(self.destructive, |rule| rule.policy),
                false,
            )
        });
        policies.fold(
            (PermissionPolicy::Auto, false),
            |(strict, human), (policy, human_only)| {
                let policy = if strictness(policy) > strictness(strict) {
                    policy
                } else {
                    strict
                };
                (policy, human || human_only)
            },
        )
    }
}

fn matching<'a>(
    rules: impl Iterator<Item = &'a PermissionRule>,
    subject: &Subject,
    resource: &Resource,
) -> Result<Vec<&'a PermissionRule>, String> {
    let mut matches = Vec::new();
    for rule in rules {
        if subject.matches(rule, resource)? {
            matches.push(rule);
        }
    }
    Ok(matches)
}

fn deny(reason: String) -> PermissionDecision {
    decision(PermissionPolicy::Deny, reason)
}

fn unverified(request: &PermissionRequest, error: &str) -> PermissionDecision {
    let action = request.action.as_str();
    deny(format!(
        "{} ({action}): the path could not be verified. {error}",
        request.tool
    ))
}

/// The first of the strictest decisions.
fn strictest(actions: &[PermissionDecision]) -> PermissionDecision {
    let allowed = decision(PermissionPolicy::Auto, "Allowed automatically.".into());
    actions.iter().fold(allowed, |strict, entry| {
        if strictness(entry.policy) > strictness(strict.policy) {
            entry.clone()
        } else {
            strict
        }
    })
}

fn reasons(action: Option<String>, risks: &[&PermissionRisk]) -> String {
    let risks = risks
        .iter()
        .map(|risk| format!("{}: {}", risk.label, risk.detail));
    action
        .into_iter()
        .chain(risks)
        .filter(|reason| !reason.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
