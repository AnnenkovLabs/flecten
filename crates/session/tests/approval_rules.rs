//! Rules that a user makes for good while a request waits.

use std::sync::{Arc, Mutex};

use fl_base::Abort;
use fl_events::approval::{
    ApprovalChoice, ApprovalResolver, PermissionAction as Action, PermissionPolicy as Policy,
    PermissionRule,
};
use fl_policy::{Remember, RuleEngine, RuleEngineOptions};
use fl_ports::PermissionEngine;

use crate::approvals::{Desk, decided, force_push, rules};
use crate::support::{Gate, lock};

/// Settings whose write goes on until the gate opens, and what they were given.
fn slow_settings(gate: &Gate, writes: &Arc<Mutex<Vec<Vec<PermissionRule>>>>) -> Remember {
    let (gate, writes) = (gate.clone(), writes.clone());
    Arc::new(move |rules, signal| {
        let (gate, writes) = (gate.clone(), writes.clone());
        Box::pin(async move {
            gate.cancelled().await;
            signal.check()?;
            lock(&writes).push(rules);
            Ok(())
        })
    })
}

#[tokio::test]
async fn a_rule_for_good_counts_only_after_it_is_saved() {
    let (gate, writes) = (Gate::new(), Arc::default());
    let remember = Some(slow_settings(&gate, &writes));
    let desk = Desk::new(RuleEngine::new(
        rules(Action::Shell, Policy::Ask),
        None,
        remember,
    ));
    let (id, waiting) = desk.ask(&desk.engine, &force_push(), &Abort::new());
    let answer = desk.waiters.respond(&id, ApprovalChoice::AllowAlways, None);
    let answer = tokio::spawn(answer);
    tokio::task::yield_now().await;
    assert_eq!(desk.engine.check(&force_push()).policy, Policy::Ask);
    assert_eq!(desk.resolved(), 0);
    gate.cancel();
    answer.await.unwrap().unwrap();
    assert_eq!(waiting.await.unwrap().choice, ApprovalChoice::AllowAlways);
    assert_eq!(desk.engine.check(&force_push()).policy, Policy::Allow);
    let writes = lock(&writes);
    let risks: Vec<_> = writes[0].iter().map(|rule| rule.risk.as_deref()).collect();
    assert_eq!(risks, [None, Some("git-push-force")]);
}

#[tokio::test]
async fn a_rule_that_cannot_be_saved_denies_the_call() {
    let failing: Remember =
        Arc::new(|_, _| Box::pin(async { Err(fl_base::Error::internal("disk full")) }));
    let ask = rules(Action::Shell, Policy::Ask);
    let desk = Desk::new(RuleEngine::new(ask, None, Some(failing)));
    let (id, waiting) = desk.ask(&desk.engine, &force_push(), &Abort::new());
    let answer = desk.waiters.respond(&id, ApprovalChoice::AllowAlways, None);
    let error = answer.await.err().unwrap();
    assert_eq!(
        error.message,
        "Permission was not saved; the call was denied. disk full"
    );
    let denied = decided(ApprovalChoice::Deny, ApprovalResolver::Persistence);
    assert_eq!(waiting.await.unwrap(), denied);
    assert_eq!(desk.engine.check(&force_push()).policy, Policy::Ask);
}

#[tokio::test]
async fn a_stop_or_new_rules_during_the_save_leave_no_grant() {
    let (gate, writes) = (Gate::new(), Arc::default());
    let remember = || Some(slow_settings(&gate, &writes));
    let ask = || rules(Action::Shell, Policy::Ask);

    let desk = Desk::new(RuleEngine::new(ask(), None, remember()));
    let signal = Abort::new();
    let (id, waiting) = desk.ask(&desk.engine, &force_push(), &signal);
    let answer = desk.waiters.respond(&id, ApprovalChoice::AllowAlways, None);
    let stopped_answer = tokio::spawn(answer);
    tokio::task::yield_now().await;
    signal.cancel();
    assert_eq!(waiting.await.unwrap().by, ApprovalResolver::Aborted);

    let changed = Desk::new(RuleEngine::new(ask(), None, remember()));
    let (id, waiting) = changed.ask(&changed.engine, &force_push(), &Abort::new());
    let answer = changed
        .waiters
        .respond(&id, ApprovalChoice::AllowAlways, None);
    let changed_answer = tokio::spawn(answer);
    tokio::task::yield_now().await;
    let note = PermissionRule {
        note: Some("New policy".into()),
        ..PermissionRule::new(Action::Shell, Policy::Ask)
    };
    changed.engine.replace_rules(RuleEngineOptions {
        rules: vec![note],
        ..RuleEngineOptions::default()
    });

    gate.cancel();
    assert!(stopped_answer.await.unwrap().unwrap().is_none());
    let error = changed_answer.await.unwrap().err().unwrap();
    assert!(
        error.message.contains("Permission policy changed"),
        "{}",
        error.message
    );
    assert_eq!(waiting.await.unwrap().choice, ApprovalChoice::Deny);
    assert!(lock(&writes).is_empty());
    for desk in [desk, changed] {
        assert_eq!(desk.engine.check(&force_push()).policy, Policy::Ask);
    }
}
