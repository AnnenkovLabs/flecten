//! Which rule decides a request.

use std::cell::OnceCell;
use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use fl_base::paths::canonical_path;
use fl_base::utf16;
use fl_events::approval::{
    PermissionAction, PermissionDecision, PermissionPolicy, PermissionRequest, PermissionRule,
    ToolSafety,
};
use fl_ports::permission_path;

use super::permission_request_key;

/// How strict a policy is; the strictest of several counts.
pub(super) fn strictness(policy: PermissionPolicy) -> u8 {
    match policy {
        PermissionPolicy::Deny => 3,
        PermissionPolicy::Ask => 2,
        PermissionPolicy::Allow => 1,
        PermissionPolicy::Auto => 0,
    }
}

pub(super) fn decision(policy: PermissionPolicy, reason: String) -> PermissionDecision {
    PermissionDecision {
        policy,
        reason,
        approval_id: None,
        review: false,
        human_only: false,
    }
}

/// A request with what its rules need and is costly to work out.
pub(super) struct Subject<'a> {
    pub request: &'a PermissionRequest,
    key: OnceCell<String>,
}

/// One resource of a request.
pub(super) struct Resource {
    path: Option<PathBuf>,
    /// Where its links lead; an error text when that cannot be told.
    real: OnceCell<Result<PathBuf, String>>,
}

impl Resource {
    pub fn new(path: Option<&str>, cwd: &str) -> Self {
        let path = path.map(|path| permission_path(path, Path::new(cwd)));
        Self {
            path,
            real: OnceCell::new(),
        }
    }
}

impl<'a> Subject<'a> {
    pub fn new(request: &'a PermissionRequest) -> Self {
        Self {
            request,
            key: OnceCell::new(),
        }
    }

    pub fn key(&self) -> &str {
        self.key
            .get_or_init(|| permission_request_key(self.request))
    }

    /// Whether the rule is about this resource. An error when only its links would tell and they
    /// cannot be followed.
    pub fn matches(&self, rule: &PermissionRule, resource: &Resource) -> Result<bool, String> {
        let request = self.request;
        let cwd = Path::new(&request.cwd);
        let is_same_folder =
            |folder: &str| permission_path(folder, cwd) == permission_path(&request.cwd, cwd);
        if rule.action != request.action
            || rule.tool.as_ref().is_some_and(|tool| *tool != request.tool)
            || rule
                .request_key
                .as_ref()
                .is_some_and(|key| key != self.key())
            || rule
                .cwd
                .as_deref()
                .is_some_and(|folder| !is_same_folder(folder))
        {
            return Ok(false);
        }
        let Some(prefix) = &rule.path_prefix else {
            return Ok(true);
        };
        let Some(path) = &resource.path else {
            return Ok(false);
        };
        let prefix = permission_path(prefix, cwd);
        if path.starts_with(&prefix) {
            return Ok(true);
        }
        if rule.action == PermissionAction::ExternalPath {
            return Ok(false);
        }
        let follow = |path: &Path| {
            let real = canonical_path(path).map_err(|error| error.message)?;
            Ok(permission_path(&real.to_string_lossy(), cwd))
        };
        let real = resource
            .real
            .get_or_init(|| follow(path))
            .as_ref()
            .map_err(String::clone)?;
        // A folder of a rule that cannot be resolved protects by its name alone.
        Ok(follow(&prefix).is_ok_and(|prefix: PathBuf| real.starts_with(prefix)))
    }
}

/// How narrow a rule is; the narrowest that matches decides.
pub(super) fn specificity(rule: &PermissionRule) -> u8 {
    let has =
        |field: &Option<String>| u8::from(field.as_ref().is_some_and(|text| !text.is_empty()));
    has(&rule.request_key) * 8 + has(&rule.path_prefix) * 2 + has(&rule.tool)
}

/// Decides by the rules that match. A `deny` of the user wins over any `allow`. The default of a
/// kind of actions counts only where no other rule matches, so that a kind that is denied by default
/// can be opened for single folders.
pub(super) fn resolve(
    matches: &[&PermissionRule],
    request: &PermissionRequest,
    human_only: bool,
) -> PermissionDecision {
    let (baseline, explicit): (Vec<_>, Vec<_>) = matches.iter().partition(|rule| rule.baseline);
    let denied = |rules: &[&PermissionRule]| {
        let rule = rules
            .iter()
            .find(|rule| rule.policy == PermissionPolicy::Deny);
        rule.map(|rule| decision(PermissionPolicy::Deny, explain(rule, request)))
    };
    if let Some(denied) = denied(&explicit) {
        return denied;
    }
    if human_only {
        let reason = "Provider protection requires human approval for this exact operation.";
        return PermissionDecision {
            human_only: true,
            ..decision(PermissionPolicy::Ask, reason.into())
        };
    }
    if let Some(rule) = matches.iter().find(|rule| is_checkpoint(rule)) {
        let ask = decision(PermissionPolicy::Ask, explain(rule, request));
        return PermissionDecision {
            human_only: true,
            ..ask
        };
    }
    let pool = if explicit.is_empty() {
        baseline
    } else {
        explicit
    };
    if let Some(denied) = denied(&pool) {
        return denied;
    }
    let narrowest = pool.iter().min_by_key(|rule| {
        let length = rule.path_prefix.as_deref().map_or(0, utf16::len);
        Reverse((specificity(rule), length, strictness(rule.policy)))
    });
    match narrowest {
        None => decision(
            PermissionPolicy::Ask,
            format!("{}: no matching rule; approval required.", request.tool),
        ),
        Some(rule)
            if rule.policy == PermissionPolicy::Auto
                && request.safety != Some(ToolSafety::Bounded) =>
        {
            let reason = format!(
                "{}: unbounded operation requires independent review or user approval.",
                request.tool
            );
            PermissionDecision {
                review: true,
                ..decision(PermissionPolicy::Ask, reason)
            }
        }
        Some(rule) => decision(rule.policy, explain(rule, request)),
    }
}

/// An ask that needs a fresh answer of a human every time.
pub(super) fn is_checkpoint(rule: &PermissionRule) -> bool {
    rule.policy == PermissionPolicy::Ask && rule.checkpoint == Some(true)
}

fn explain(rule: &PermissionRule, request: &PermissionRequest) -> String {
    let policy = match rule.policy {
        PermissionPolicy::Deny => "denied by rule",
        PermissionPolicy::Ask => "approval required",
        PermissionPolicy::Auto => "allowed automatically by rule",
        PermissionPolicy::Allow => "allowed by rule",
    };
    let note = rule.note.as_ref().filter(|note| !note.is_empty());
    let note = note
        .map(|note| format!(" Note: {note}."))
        .unwrap_or_default();
    format!(
        "{} ({}): {policy}.{note}",
        request.tool,
        request.action.as_str()
    )
}

/// Whether a rule opens a single folder for a tool that no rule denies as a whole.
pub(super) fn has_scoped_permit(
    rules: &[PermissionRule],
    action: PermissionAction,
    tool: &str,
    cwd: &str,
) -> bool {
    let folder = Path::new(cwd);
    let normal = permission_path(cwd, folder);
    let applies = |rule: &&PermissionRule| {
        !rule.baseline
            && rule.risk.is_none()
            && rule.action == action
            && rule.tool.as_ref().is_none_or(|name| name == tool)
            && rule
                .cwd
                .as_ref()
                .is_none_or(|name| permission_path(name, folder) == normal)
    };
    let is_broad = |rule: &PermissionRule| rule.path_prefix.is_none() && rule.request_key.is_none();
    let mut own = rules.iter().filter(applies);
    if own
        .clone()
        .any(|rule| rule.policy == PermissionPolicy::Deny && is_broad(rule))
    {
        return false;
    }
    own.any(|rule| rule.policy != PermissionPolicy::Deny && rule.path_prefix.is_some())
}
