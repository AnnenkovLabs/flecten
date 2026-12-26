//! Asks that need a fresh answer of a human every time.

use fl_events::approval::{
    ApprovalChoice, PermissionAction as Action, PermissionPolicy as Policy, PermissionRequest,
    PermissionRule,
};
use fl_policy::{RuleEngine, permission_request_key};
use fl_ports::PermissionEngine;

use crate::support::{
    ask, below, checkpoint, child, echo, engine, options, policy, remember, risk, rule,
};

fn exact(request: &PermissionRequest) -> PermissionRule {
    PermissionRule {
        tool: Some(request.tool.clone()),
        request_key: Some(permission_request_key(request)),
        ..rule(request.action, Policy::Allow)
    }
}

fn needs_human(engine: &RuleEngine, request: &PermissionRequest) -> bool {
    let decision = engine.check(request);
    decision.policy == Policy::Ask && decision.human_only && !decision.review
}

#[test]
fn a_checkpoint_beats_an_exact_grant_and_cannot_be_remembered() {
    let (remember, saved) = remember();
    let rules = options(vec![exact(&echo()), checkpoint(Action::Shell)]);
    let engine = RuleEngine::new(rules, None, Some(remember));
    assert!(needs_human(&engine, &echo()));
    let id = ask(&engine, &echo());
    assert!(engine.pending()[0].human_only);
    for (id, choice) in [
        (id, ApprovalChoice::AllowAlways),
        (ask(&engine, &echo()), ApprovalChoice::AllowSession),
    ] {
        let answer = engine.approve(&id, choice, None).unwrap();
        assert_eq!(answer.choice, ApprovalChoice::AllowOnce);
        assert!(answer.persistence.is_none());
    }
    assert!(saved.lock().unwrap().is_empty());
    assert!(needs_human(&engine, &echo()));
}

#[test]
fn a_checkpoint_on_one_resource_counts_for_the_whole_operation() {
    let paths = ["public/a", "private/b"].map(String::from).to_vec();
    let request = PermissionRequest {
        action: Action::Write,
        tool: "move".into(),
        paths,
        ..echo()
    };
    let engine = engine(vec![
        exact(&request),
        below("private", checkpoint(Action::Write)),
    ]);
    assert!(needs_human(&engine, &request));
}

#[test]
fn a_risk_checkpoint_beats_an_exact_risk_grant() {
    let request = PermissionRequest {
        risks: vec![risk("destroy")],
        ..echo()
    };
    let of_risk = |rule| PermissionRule {
        risk: Some("destroy".into()),
        ..rule
    };
    let granted = vec![exact(&request), of_risk(exact(&request))];
    assert_eq!(policy(&engine(granted.clone()), &request), Policy::Allow);
    let engine = engine([granted, vec![of_risk(checkpoint(Action::Shell))]].concat());
    assert!(needs_human(&engine, &request));
    let id = ask(&engine, &request);
    let answer = engine
        .approve(&id, ApprovalChoice::AllowAlways, None)
        .unwrap();
    assert_eq!(answer.choice, ApprovalChoice::AllowOnce);
    assert!(needs_human(&engine, &request));
}

#[test]
fn a_checkpoint_of_the_parent_beats_grants_below_it() {
    let parent = engine(vec![rule(Action::Shell, Policy::Ask)]);
    let child = child(vec![rule(Action::Shell, Policy::Allow)], &parent);
    child.approve(&ask(&child, &echo()), ApprovalChoice::AllowSession, None);
    assert_eq!(policy(&child, &echo()), Policy::Allow);
    parent.replace_rules(options(vec![checkpoint(Action::Shell)]));
    assert!(needs_human(&child, &echo()));
    assert!(
        child
            .check(&echo())
            .reason
            .starts_with("Parent permission: ")
    );
}

#[test]
fn a_checkpoint_added_while_a_request_waits_still_counts() {
    let engine = engine(vec![rule(Action::Shell, Policy::Ask)]);
    let id = ask(&engine, &echo());
    engine.replace_rules(options(vec![checkpoint(Action::Shell)]));
    let answer = engine
        .approve(&id, ApprovalChoice::AllowSession, None)
        .unwrap();
    assert_eq!(answer.choice, ApprovalChoice::AllowOnce);
    assert_eq!(policy(&engine, &echo()), Policy::Ask);
}
