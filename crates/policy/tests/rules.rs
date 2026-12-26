//! Which rule decides, and what a decision says.

use fl_events::approval::{
    ApprovalChoice, PermissionAction as Action, PermissionPolicy as Policy, PermissionRequest,
    PermissionRule, ToolSafety,
};
use fl_policy::RuleEngine;
use fl_ports::{PermissionAuthority, PermissionEngine};

use crate::support::{below, checkpoint, child, echo, engine, options, policy, risk, rule};

fn request(action: Action, tool: &str, path: Option<&str>) -> PermissionRequest {
    PermissionRequest {
        path: path.map(str::to_owned),
        ..PermissionRequest::new(action, tool, "/workspace")
    }
}

fn of(tool: &str, rule: PermissionRule) -> PermissionRule {
    PermissionRule {
        tool: Some(tool.into()),
        ..rule
    }
}

#[test]
fn matches_exact_tool_names_and_normalized_path_prefixes() {
    let engine = engine(vec![
        below("src", of("write", rule(Action::Write, Policy::Allow))),
        of("write", rule(Action::Write, Policy::Ask)),
    ]);
    let decide = |tool, path| policy(&engine, &request(Action::Write, tool, Some(path)));
    assert_eq!(decide("write", "src/main.ts"), Policy::Allow);
    assert_eq!(decide("write", "src2/main.ts"), Policy::Ask);
    assert_eq!(decide("Write", "src/main.ts"), Policy::Ask);
    assert_eq!(decide("write", "../src/main.ts"), Policy::Ask);
}

#[test]
fn says_which_rule_decided() {
    let note = Some("Network disabled".into());
    let engine = engine(vec![
        of("read", rule(Action::Read, Policy::Allow)),
        PermissionRule {
            note,
            ..of("fetch", rule(Action::Network, Policy::Deny))
        },
        of("bash", rule(Action::Shell, Policy::Auto)),
    ]);
    let read = engine.check(&request(Action::Read, "read", Some("AGENTS.md")));
    assert_eq!(
        (read.policy, read.reason.as_str()),
        (Policy::Allow, "read (read): allowed by rule.")
    );
    let denied = engine.check(&request(Action::Network, "fetch", None));
    assert_eq!(denied.policy, Policy::Deny);
    assert_eq!(
        denied.reason,
        "fetch (network): denied by rule. Note: Network disabled."
    );
    let auto = engine.check(&request(Action::Shell, "bash", None));
    assert_eq!((auto.policy, auto.review), (Policy::Ask, true));
    assert_eq!(
        auto.reason,
        "bash: unbounded operation requires independent review or user approval."
    );
    let unknown = engine.check(&request(Action::Mcp, "send", None));
    assert_eq!((unknown.policy, unknown.review), (Policy::Ask, false));
    assert_eq!(unknown.reason, "send: no matching rule; approval required.");
}

#[test]
fn asks_and_takes_one_answer() {
    let engine = engine(Vec::new());
    let id = engine.decide(&echo()).approval_id.unwrap();
    assert_eq!(engine.pending().len(), 1);
    let answer = engine
        .approve(&id, ApprovalChoice::AllowOnce, Some("  as it is "))
        .unwrap();
    assert_eq!(answer.choice, ApprovalChoice::AllowOnce);
    assert_eq!(answer.feedback.as_deref(), Some("  as it is "));
    assert!(engine.pending().is_empty());
    assert!(
        engine
            .approve(&id, ApprovalChoice::AllowOnce, None)
            .is_none()
    );
    assert_eq!(policy(&engine, &echo()), Policy::Ask);
}

#[test]
fn a_default_gives_way_to_a_narrower_rule_but_a_deny_does_not() {
    let baseline = rule(Action::Write, Policy::Deny).into_baseline();
    let open = below("src", rule(Action::Write, Policy::Allow));
    let write = |path| request(Action::Write, "write", Some(path));
    let scoped = engine(vec![baseline.clone(), open.clone()]);
    assert_eq!(policy(&scoped, &write("src/a")), Policy::Allow);
    assert_eq!(policy(&scoped, &write("docs/a")), Policy::Deny);
    assert!(!scoped.is_unconditionally_denied(Action::Write, "write", "/workspace"));
    assert!(engine(vec![baseline]).is_unconditionally_denied(Action::Write, "write", "/workspace"));
    let denied = engine(vec![rule(Action::Write, Policy::Deny), open]);
    assert_eq!(policy(&denied, &write("src/a")), Policy::Deny);
    assert!(denied.is_unconditionally_denied(Action::Write, "write", "/workspace"));
    assert!(child(Vec::new(), &denied).is_unconditionally_denied(
        Action::Write,
        "write",
        "/workspace"
    ));
}

#[test]
fn a_mandatory_deny_wins_and_every_resource_is_checked() {
    let paths = ["/workspace/public/a", "/workspace/private/b"]
        .map(String::from)
        .to_vec();
    let call = PermissionRequest {
        paths,
        ..request(Action::Write, "move", Some("public/a"))
    };
    let key = Some(fl_policy::permission_request_key(&call));
    let engine = engine(vec![
        below("private", rule(Action::Write, Policy::Deny)),
        PermissionRule {
            request_key: key,
            ..of("move", rule(Action::Write, Policy::Allow))
        },
    ]);
    assert_eq!(policy(&engine, &call), Policy::Deny);
}

#[test]
fn a_risk_is_allowed_only_below_the_path_of_its_rule() {
    let allow = below("safe", rule(Action::Shell, Policy::Allow));
    let engine = engine(vec![
        rule(Action::Shell, Policy::Allow),
        PermissionRule {
            risk: Some("destroy".into()),
            ..allow
        },
    ]);
    let destroy = |path: &str| PermissionRequest {
        path: Some(path.into()),
        risks: vec![risk("destroy")],
        ..echo()
    };
    assert_eq!(policy(&engine, &destroy("safe/a")), Policy::Allow);
    let asked = engine.check(&destroy("other/a"));
    assert_eq!(
        (asked.policy, asked.reason.as_str()),
        (Policy::Ask, "Destroy: No undo")
    );
}

#[cfg(unix)]
#[test]
fn a_denied_folder_stays_denied_through_a_link() {
    let dir = fl_base::testing::temp_dir();
    std::fs::create_dir(dir.join("private")).unwrap();
    std::os::unix::fs::symlink(dir.join("private"), dir.join("open")).unwrap();
    let engine = engine(vec![
        rule(Action::Read, Policy::Allow),
        below("private", rule(Action::Read, Policy::Deny)),
    ]);
    let cwd = dir.to_string_lossy();
    let read = |path: &str| PermissionRequest {
        path: Some(path.into()),
        ..PermissionRequest::new(Action::Read, "read", &cwd)
    };
    assert_eq!(policy(&engine, &read("open/key")), Policy::Deny);
    assert_eq!(policy(&engine, &read("other")), Policy::Allow);
}

#[test]
fn only_an_unbounded_auto_action_may_be_reviewed() {
    let auto = || vec![rule(Action::Shell, Policy::Auto)];
    let ask = || vec![rule(Action::Shell, Policy::Ask)];
    let review = |engine: &RuleEngine, request: &PermissionRequest| engine.check(request).review;
    assert!(review(&engine(auto()), &echo()));
    let bounded = PermissionRequest {
        safety: Some(ToolSafety::Bounded),
        ..echo()
    };
    assert_eq!(policy(&engine(auto()), &bounded), Policy::Auto);
    assert!(!review(&engine(Vec::new()), &echo()));
    assert!(!review(&engine(ask()), &echo()));

    let mixed = engine(
        [
            auto(),
            vec![below("manual", rule(Action::Shell, Policy::Ask))],
        ]
        .concat(),
    );
    let paths = ["automatic/a", "manual/b"].map(String::from).to_vec();
    assert!(!review(&mixed, &PermissionRequest { paths, ..echo() }));
    let risks = vec![risk("destroy")];
    assert!(!review(
        &engine(auto()),
        &PermissionRequest { risks, ..echo() }
    ));

    assert!(review(&child(auto(), &engine(auto())), &echo()));
    assert!(!review(&child(auto(), &engine(ask())), &echo()));
    assert!(!review(&child(ask(), &engine(auto())), &echo()));
}

#[test]
fn full_access_answers_provider_protection_but_not_denies_or_checkpoints() {
    let full = |more: Vec<PermissionRule>| {
        let defaults = [Action::Write, Action::Shell];
        let defaults = defaults.map(|action| rule(action, Policy::Allow).into_baseline());
        let rules = defaults.into_iter().chain(more).collect();
        fl_policy::RuleEngineOptions {
            destructive: Some(Policy::Allow),
            ..options(rules)
        }
    };
    let write = PermissionRequest {
        human_only: true,
        ..request(Action::Write, "write", None)
    };
    let parent = engine(vec![rule(Action::Write, Policy::Allow).into_baseline()]);
    let child = child(vec![rule(Action::Write, Policy::Allow)], &parent);
    for engine in [&parent, &child] {
        let decision = engine.check(&write);
        assert_eq!((decision.policy, decision.human_only), (Policy::Ask, true));
    }
    parent.replace_rules(full(Vec::new()));
    assert!(child.full_access());
    for engine in [&parent, &child] {
        assert_eq!(policy(engine, &write), Policy::Allow);
        let desktop = PermissionRequest {
            tool: "desktop".into(),
            ..write.clone()
        };
        assert_eq!(policy(engine, &desktop), Policy::Ask);
    }
    parent.replace_rules(full(vec![rule(Action::Write, Policy::Deny)]));
    assert_eq!(policy(&parent, &write), Policy::Deny);
    parent.replace_rules(full(vec![checkpoint(Action::Write)]));
    assert_eq!(policy(&parent, &write), Policy::Ask);
}
