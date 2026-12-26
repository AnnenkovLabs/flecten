//! Grants that last for a session, and the folders outside the project they open.

use std::collections::HashSet;
use std::path::Path;

use fl_base::paths::canonical_path;
use fl_events::approval::{
    GrantScope, PermissionAction, PermissionPolicy, PermissionRequest, PermissionRule,
    SessionGrant, ToolSafety,
};
use fl_ports::{PermissionEngine, permission_path};

use super::approve::folder;
use super::{RuleEngine, permission_policy_key, permission_request_key};

impl RuleEngine {
    /// Grants a request for the rest of its session, here and above.
    pub(super) fn grant(&self, request: &PermissionRequest) {
        let Some(session_id) = request.session_id.as_ref().filter(|id| !id.is_empty()) else {
            return;
        };
        let mut state = self.state();
        if let Some(path) = folder(request) {
            let grants = state
                .directory_grants
                .entry(session_id.clone())
                .or_default();
            if !grants
                .iter()
                .any(|rule| rule.path_prefix.as_deref() == Some(path))
            {
                grants.push(open_folder(path));
            }
        } else {
            let key = permission_request_key(request);
            state
                .session_grants
                .entry(session_id.clone())
                .or_default()
                .insert(key);
        }
        drop(state);
        if let Some(parent) = &self.0.parent {
            parent.authority().grant_session(request);
        }
        self.notify();
    }

    pub(super) fn identity(&self) -> String {
        let parent = self
            .0
            .parent
            .as_ref()
            .map(|parent| parent.authority().policy_identity());
        let (rules, destructive, epoch) = {
            let state = self.state();
            (
                state.rules.clone(),
                state.destructive,
                state.grant_epoch.clone(),
            )
        };
        let destructive = self.destructive_or_default(destructive);
        permission_policy_key(&rules, destructive, parent.as_deref(), epoch.as_deref())
    }

    /// Only a grant in force, under the rules of the engine that everyone shares.
    pub(super) fn grant_for_journal(&self, request: &PermissionRequest) -> Option<SessionGrant> {
        if let Some(parent) = &self.0.parent {
            return parent.session_grant(request);
        }
        let owner = request.session_id.clone().filter(|id| !id.is_empty())?;
        if self.check(request).policy != PermissionPolicy::Allow {
            return None;
        }
        let scope = match folder(request) {
            Some(path) => GrantScope::Directory {
                path: real_folder(path, &request.cwd)?,
                cwd: normal(&request.cwd, &request.cwd),
            },
            None => GrantScope::Exact {
                request_key: permission_request_key(request),
            },
        };
        Some(SessionGrant {
            owner,
            policy: self.identity(),
            scope,
        })
    }

    /// Denies always win over a grant that is brought back.
    pub(super) fn restore_grant(&self, grant: &SessionGrant, owner: &str) -> bool {
        if let Some(parent) = &self.0.parent {
            return parent.restore_session_grant(grant, owner);
        }
        if owner.is_empty() || grant.owner != owner || grant.policy != self.identity() {
            return false;
        }
        match &grant.scope {
            GrantScope::Directory { path, cwd } => {
                // The folder may have become a link to another one.
                if path.is_empty() || real_folder(path, cwd).as_ref() != Some(path) {
                    return false;
                }
                let request = folder_request(path, cwd, Some(owner));
                let decision = self.check(&request);
                if decision.policy == PermissionPolicy::Deny || decision.human_only {
                    return false;
                }
                self.grant(&request);
            }
            GrantScope::Exact { request_key } => {
                let mut state = self.state();
                state
                    .session_grants
                    .entry(owner.to_owned())
                    .or_default()
                    .insert(request_key.clone());
                drop(state);
                self.notify();
            }
        }
        true
    }

    /// Folders the session may use outside its project. Shared with delegated roles; a change of
    /// the rules takes them back at once.
    pub(super) fn open_roots(&self, session_id: Option<&str>, cwd: &str) -> Vec<String> {
        let mut roots: Vec<String> = {
            let state = self.state();
            let granted = state.directory_grants.get(session_id.unwrap_or_default());
            let rules = state.rules.iter().chain(granted.into_iter().flatten());
            let opens = |rule: &&PermissionRule| {
                is_about_folders(rule, PermissionPolicy::Allow) && rule.path_prefix.is_some()
            };
            rules
                .filter(opens)
                .filter_map(|rule| rule.path_prefix.clone())
                .collect()
        };
        if let Some(parent) = &self.0.parent {
            roots.extend(parent.external_roots(session_id, cwd));
        }
        let mut seen = HashSet::new();
        roots.retain(|path| {
            seen.insert(path.clone())
                && !path.is_empty()
                && real_folder(path, cwd) == Some(normal(path, cwd))
                && self.opens(path, cwd, session_id)
        });
        roots
    }

    fn opens(&self, path: &str, cwd: &str, session_id: Option<&str>) -> bool {
        let decision = self.check(&folder_request(path, cwd, session_id));
        let is_open = matches!(
            decision.policy,
            PermissionPolicy::Allow | PermissionPolicy::Auto
        );
        is_open && !decision.human_only
    }

    pub(super) fn denied_roots(&self, cwd: &str) -> Vec<String> {
        let rules = self.state().rules.clone();
        let own = rules
            .iter()
            .filter(|rule| is_about_folders(rule, PermissionPolicy::Deny) && rule.risk.is_none());
        let mut roots: Vec<String> = own
            .filter_map(|rule| Some(normal(rule.path_prefix.as_deref()?, cwd)))
            .collect();
        if let Some(parent) = &self.0.parent {
            roots.extend(parent.external_denied_roots(cwd));
        }
        let mut seen = HashSet::new();
        roots.retain(|path| seen.insert(path.clone()));
        roots
    }

    pub(super) fn directory_rules(&self, session_id: &str) -> Vec<PermissionRule> {
        let (rules, granted, lines) = {
            let state = self.state();
            let granted = state.directory_grants.get(session_id).cloned();
            (
                state.rules.clone(),
                granted.unwrap_or_default(),
                state.lines.clone(),
            )
        };
        let lines = lines.filter(|lines| lines.owns(Some(session_id)));
        let lines = lines.map(|lines| lines.rules()).unwrap_or_default();
        let opens = |rule: &&PermissionRule| {
            is_about_folders(rule, PermissionPolicy::Allow) && rule.risk.is_none()
        };
        let mut shared: Vec<_> = rules.iter().chain(&lines).filter(opens).cloned().collect();
        shared.extend(granted);
        if let Some(parent) = &self.0.parent {
            shared.extend(parent.authority().shared_directory_rules(session_id));
        }
        shared
    }
}

fn open_folder(path: &str) -> PermissionRule {
    PermissionRule {
        path_prefix: Some(path.to_owned()),
        ..PermissionRule::new(PermissionAction::ExternalPath, PermissionPolicy::Allow)
    }
}

/// Whether a rule is about folders outside the project for every tool.
fn is_about_folders(rule: &PermissionRule, policy: PermissionPolicy) -> bool {
    rule.action == PermissionAction::ExternalPath
        && rule.policy == policy
        && rule.tool.is_none()
        && rule.request_key.is_none()
}

fn folder_request(path: &str, cwd: &str, session_id: Option<&str>) -> PermissionRequest {
    PermissionRequest {
        path: Some(path.to_owned()),
        safety: Some(ToolSafety::Bounded),
        session_id: session_id.map(str::to_owned),
        ..PermissionRequest::new(PermissionAction::ExternalPath, "directory", cwd)
    }
}

fn normal(path: &str, cwd: &str) -> String {
    permission_path(path, Path::new(cwd))
        .to_string_lossy()
        .into_owned()
}

/// Where the links of a folder lead, or nothing when that cannot be told.
fn real_folder(path: &str, cwd: &str) -> Option<String> {
    let real = canonical_path(&permission_path(path, Path::new(cwd))).ok()?;
    Some(normal(&real.to_string_lossy(), cwd))
}
