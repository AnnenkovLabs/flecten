//! An "always" answer counts only after the settings have all of its rules.

use std::sync::{Arc, Mutex};

use fl_base::{Abort, Error, Result};
use fl_events::approval::{
    ApprovalChoice, PermissionAction as Action, PermissionPolicy as Policy, PermissionRequest,
    PermissionRule,
};
use fl_policy::{Remember, RuleEngine, RuleEngineOptions};
use fl_ports::PermissionEngine;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::support::{Saved, ask, child, echo, engine, options, policy, remember, risk, rule};

fn push() -> PermissionRequest {
    PermissionRequest {
        risks: vec![risk("git-push-force")],
        ..echo()
    }
}

fn asking() -> RuleEngineOptions {
    options(vec![rule(Action::Shell, Policy::Ask)])
}

/// Settings that hold every write back until they are released.
struct Slow {
    release: oneshot::Sender<()>,
    started: oneshot::Receiver<()>,
    saved: Saved,
}

fn slow() -> (Remember, Slow) {
    let (release, released) = oneshot::channel();
    let (start, started) = oneshot::channel();
    let gate = Mutex::new(Some((start, released)));
    let saved = Saved::default();
    let store = saved.clone();
    let remember: Remember = Arc::new(move |rules, signal: Abort| {
        let (start, released) = gate.lock().unwrap().take().expect("one write");
        let store = store.clone();
        Box::pin(async move {
            let _ = start.send(());
            let _ = released.await;
            signal.check()?;
            store.lock().unwrap().push(rules);
            Ok(())
        })
    });
    (
        remember,
        Slow {
            release,
            started,
            saved,
        },
    )
}

/// Answers "always" and lets the saving run by itself.
fn always(engine: &RuleEngine) -> (String, JoinHandle<Result<()>>) {
    let id = ask(engine, &push());
    let answer = engine
        .approve(&id, ApprovalChoice::AllowAlways, None)
        .unwrap();
    (
        id,
        tokio::spawn(answer.persistence.expect("the rules are saved")),
    )
}

fn risks(rules: &[PermissionRule]) -> Vec<Option<&str>> {
    rules.iter().map(|rule| rule.risk.as_deref()).collect()
}

#[tokio::test]
async fn the_rules_of_an_operation_and_its_risks_count_together_once_saved() {
    let (remember, slow) = slow();
    let engine = RuleEngine::new(asking(), None, Some(remember));
    let (_, saving) = always(&engine);
    slow.started.await.unwrap();
    assert_eq!(policy(&engine, &push()), Policy::Ask);
    slow.release.send(()).unwrap();
    saving.await.unwrap().unwrap();
    assert_eq!(policy(&engine, &push()), Policy::Allow);
    let saved = slow.saved.lock().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(risks(&saved[0]), [None, Some("git-push-force")]);
}

#[tokio::test]
async fn a_failed_write_allows_nothing() {
    let remember: Remember = Arc::new(|_, _| Box::pin(async { Err(Error::invalid("disk full")) }));
    let engine = RuleEngine::new(asking(), None, Some(remember));
    let (_, saving) = always(&engine);
    assert_eq!(saving.await.unwrap().unwrap_err().message, "disk full");
    assert_eq!(policy(&engine, &push()), Policy::Ask);
    assert_eq!(policy(&engine, &echo()), Policy::Ask);
}

#[tokio::test]
async fn a_cancel_during_the_write_stops_it() {
    let (remember, slow) = slow();
    let engine = RuleEngine::new(asking(), None, Some(remember));
    let (id, saving) = always(&engine);
    slow.started.await.unwrap();
    engine.cancel(&id);
    slow.release.send(()).unwrap();
    let error = saving.await.unwrap().unwrap_err();
    assert_eq!(error.message, "Permission approval was cancelled");
    assert!(slow.saved.lock().unwrap().is_empty());
    assert_eq!(policy(&engine, &push()), Policy::Ask);
}

#[tokio::test]
async fn new_rules_stop_the_write_even_when_they_still_ask() {
    let (remember, slow) = slow();
    let engine = RuleEngine::new(asking(), None, Some(remember));
    let (_, saving) = always(&engine);
    slow.started.await.unwrap();
    let note = Some("New policy".into());
    engine.replace_rules(options(vec![PermissionRule {
        note,
        ..rule(Action::Shell, Policy::Ask)
    }]));
    slow.release.send(()).unwrap();
    let error = saving.await.unwrap().unwrap_err();
    assert_eq!(
        error.message,
        "Permission policy changed while saving the grant"
    );
    assert!(slow.saved.lock().unwrap().is_empty());
    assert_eq!(policy(&engine, &push()), Policy::Ask);
}

#[tokio::test]
async fn a_revoke_below_stops_the_write_of_the_parent() {
    let (remember, slow) = slow();
    let parent = RuleEngine::new(asking(), None, Some(remember));
    let child = child(vec![rule(Action::Shell, Policy::Ask)], &parent);
    let (_, saving) = always(&child);
    slow.started.await.unwrap();
    child.replace_rules(options(vec![rule(Action::Shell, Policy::Deny)]));
    slow.release.send(()).unwrap();
    let error = saving.await.unwrap().unwrap_err();
    assert_eq!(
        error.message,
        "Permission policy changed while saving the grant"
    );
    assert!(slow.saved.lock().unwrap().is_empty());
    assert_eq!(policy(&parent, &push()), Policy::Ask);
    assert_eq!(policy(&child, &push()), Policy::Deny);
}

#[tokio::test]
async fn new_rules_before_the_write_starts_stop_it_too() {
    let (remember, saved) = remember();
    let engine = RuleEngine::new(asking(), None, Some(remember));
    let id = ask(&engine, &push());
    let answer = engine
        .approve(&id, ApprovalChoice::AllowAlways, None)
        .unwrap();
    engine.replace_rules(asking());
    assert!(answer.persistence.unwrap().await.is_err());
    assert!(saved.lock().unwrap().is_empty());
}

#[tokio::test]
async fn without_settings_above_a_child_keeps_the_rule_for_itself_and_its_parent() {
    let parent = engine(vec![rule(Action::Shell, Policy::Ask)]);
    let child = child(vec![rule(Action::Shell, Policy::Ask)], &parent);
    let (_, saving) = always(&child);
    saving.await.unwrap().unwrap();
    assert_eq!(policy(&child, &push()), Policy::Allow);
    assert_eq!(policy(&parent, &push()), Policy::Allow);
}
