//! Folders outside the project that a session may use.

use fl_base::testing::{absolute, temp_dir};
use fl_events::approval::{
    ApprovalChoice, GrantScope, PermissionAction as Action, PermissionPolicy as Policy,
    PermissionRequest, ToolSafety,
};
use fl_policy::{RuleEngine, default_temp_paths, default_temp_permission_rules};
use fl_ports::PermissionEngine;

use crate::support::{ask, below, checkpoint, child, engine, options, policy, remember, rule};

fn folder(path: &str) -> PermissionRequest {
    PermissionRequest {
        path: Some(path.into()),
        session_id: Some("chat".into()),
        safety: Some(ToolSafety::Bounded),
        ..PermissionRequest::new(Action::ExternalPath, "read", "/work")
    }
}

fn asking() -> Vec<fl_events::approval::PermissionRule> {
    vec![rule(Action::ExternalPath, Policy::Ask)]
}

fn roots(engine: &RuleEngine) -> Vec<String> {
    engine.external_roots(Some("chat"), "/work")
}

#[test]
fn a_grant_below_opens_the_folder_for_the_whole_chat_until_the_rules_change() {
    let parent = engine(asking());
    let (open, nested) = (absolute("/reference"), absolute("/reference/nested"));
    let (one, sibling) = (child(asking(), &parent), child(asking(), &parent));
    one.approve(
        &ask(&one, &folder(&open)),
        ApprovalChoice::AllowSession,
        None,
    );
    for engine in [&parent, &one, &sibling] {
        assert_eq!(policy(engine, &folder(&nested)), Policy::Allow);
        assert_eq!(roots(engine), [open.as_str()]);
        assert_eq!(engine.external_roots(Some("other-chat"), "/work"), [""; 0]);
    }
    parent.replace_rules(options(asking()));
    assert_eq!(policy(&one, &folder(&open)), Policy::Ask);
    assert_eq!(roots(&one), [""; 0]);
}

#[tokio::test]
async fn saved_folders_are_kept_one_by_one_and_open_for_delegated_roles() {
    let (remember, saved) = remember();
    let parent = RuleEngine::new(options(asking()), None, Some(remember));
    let one = child(vec![rule(Action::ExternalPath, Policy::Allow)], &parent);
    let folders = ["/reference/a", "/reference/b"].map(absolute);
    for path in &folders {
        let id = ask(&one, &folder(path));
        let answer = one.approve(&id, ApprovalChoice::AllowAlways, None).unwrap();
        answer.persistence.unwrap().await.unwrap();
    }
    let prefixes: Vec<_> = saved
        .lock()
        .unwrap()
        .iter()
        .flatten()
        .filter_map(|rule| rule.path_prefix.clone())
        .collect();
    assert_eq!(prefixes, folders);
    assert_eq!(roots(&parent), folders);
    assert_eq!(roots(&one), folders);
    let sibling = child(vec![rule(Action::Read, Policy::Allow)], &parent);
    assert_eq!(
        policy(&sibling, &folder(&absolute("/reference/a/file"))),
        Policy::Allow
    );
    assert_eq!(roots(&sibling), folders);
    let restricted = child(vec![rule(Action::ExternalPath, Policy::Deny)], &parent);
    assert_eq!(roots(&restricted), [""; 0]);
    parent.replace_rules(options(vec![rule(Action::ExternalPath, Policy::Deny)]));
    assert_eq!(roots(&one), [""; 0]);
}

#[test]
fn a_denied_or_checked_folder_is_not_open() {
    let open = below("/reference", rule(Action::ExternalPath, Policy::Allow));
    let secret = below(
        "/reference/secret",
        rule(Action::ExternalPath, Policy::Deny),
    );
    let parent = engine(vec![open.clone(), secret]);
    assert_eq!(
        policy(&parent, &folder("/reference/secret/key")),
        Policy::Deny
    );
    let one = child(
        vec![below("/other", rule(Action::ExternalPath, Policy::Deny))],
        &parent,
    );
    assert_eq!(
        one.external_denied_roots("/work"),
        ["/other", "/reference/secret"]
    );
    let checked = engine(vec![open, checkpoint(Action::ExternalPath)]);
    assert_eq!(roots(&checked), [""; 0]);
}

#[cfg(unix)]
#[test]
fn a_folder_replaced_by_a_link_is_closed_again() {
    let dir = temp_dir();
    let external = dir.join("reference");
    std::fs::create_dir(&external).unwrap();
    let path = external.to_string_lossy().into_owned();
    let engine = engine(asking());
    engine.approve(
        &ask(&engine, &folder(&path)),
        ApprovalChoice::AllowSession,
        None,
    );
    assert_eq!(roots(&engine), [path.as_str()]);
    let grant = engine.session_grant(&folder(&path)).unwrap();
    assert!(matches!(&grant.scope, GrantScope::Directory { path: saved, .. } if *saved == path));
    let restarted = crate::support::engine(asking());
    assert!(restarted.restore_session_grant(&grant, "chat"));
    assert_eq!(roots(&restarted), [path.as_str()]);

    std::fs::rename(&external, dir.join("moved")).unwrap();
    std::os::unix::fs::symlink(dir.join("moved"), &external).unwrap();
    assert_eq!(roots(&engine), [""; 0]);
    let restarted = crate::support::engine(asking());
    assert!(!restarted.restore_session_grant(&grant, "chat"));
}

#[test]
fn the_temporary_folders_of_the_system_are_open() {
    let paths = default_temp_paths();
    assert!(!paths.is_empty());
    let rules = default_temp_permission_rules();
    assert_eq!(rules.len(), paths.len());
    let engine = engine([asking(), rules].concat());
    let file = std::path::Path::new(&paths[0]).join("x");
    let decision = engine.check(&folder(&file.to_string_lossy()));
    assert_eq!(decision.policy, Policy::Allow);
    assert!(decision.reason.contains("Default OS temporary directory"));
}
