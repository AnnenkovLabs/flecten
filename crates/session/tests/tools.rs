//! Which tools a run offers.

use std::collections::HashSet;
use std::sync::Arc;

use fl_base::testing::temp_dir;
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRule};
use fl_policy::{RuleEngine, RuleEngineOptions};
use fl_ports::testing::{FakeTool, session_options};
use fl_ports::{Tool, ToolRegistry, ToolSource, ToolSpec};
use fl_session::{ToolConditions, hidden_tool_specs, run_tools};

use crate::support::{Model, registry};

const NAMES: [&str; 14] = [
    "read",
    "edit",
    "write",
    "apply_patch",
    "bash",
    "batch_exec",
    "terminal",
    "jobs",
    "ask",
    "done",
    "todo",
    "grep",
    "web_search",
    "lsp",
];

fn all() -> Arc<dyn ToolRegistry> {
    let tool = |name: &&str| Arc::new(FakeTool::new(name, "")) as Arc<dyn Tool>;
    registry(NAMES.iter().map(tool).collect())
}

fn hidden(model: &str, conditions: &ToolConditions<'_>) -> HashSet<String> {
    hidden_tool_specs(&*all(), model, None, conditions)
}

fn person() -> ToolConditions<'static> {
    ToolConditions {
        questions: true,
        diagnostics: true,
        ..ToolConditions::default()
    }
}

fn set(names: &[&str]) -> HashSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn a_model_gets_one_way_to_edit() {
    let claude = hidden("claude-opus-5", &person());
    assert_eq!(claude, set(&["done", "terminal", "jobs", "apply_patch"]));
    let gpt = hidden("gpt-6", &person());
    assert_eq!(gpt, set(&["done", "terminal", "jobs", "edit"]));
}

#[test]
fn a_measured_run_has_only_what_its_model_needs() {
    let measured = ToolConditions {
        headless: true,
        benchmark: true,
        ..person()
    };
    let frontier = hidden("claude-opus-5", &measured);
    for name in ["ask", "todo", "grep", "web_search"] {
        assert!(frontier.contains(name), "{name}");
    }
    assert!(!frontier.contains("batch_exec") && !frontier.contains("bash"));
    let guided = hidden("qwen3-32b", &measured);
    assert!(guided.contains("batch_exec"));
    assert!(!guided.contains("todo") && !guided.contains("grep"));
}

#[test]
fn a_run_without_the_app_offers_only_what_can_be_used_there() {
    let mut tools = all().list();
    for name in ["module", "skill", "memory"] {
        tools.push(Arc::new(FakeTool::new(name, "")));
    }
    let dir = temp_dir();
    let options = session_options(&dir, Model::plain(), registry(tools));
    for (used, there) in [(false, &[][..]), (true, &["module", "skill", "memory"][..])] {
        let headless = ToolConditions {
            headless: true,
            questions: false,
            modules: used,
            skills: used,
            ..person()
        };
        let offered = run_tools(&options, used, &headless);
        let shown: HashSet<String> = offered.specs().into_iter().map(|spec| spec.name).collect();
        for name in [
            "ask", "done", "terminal", "jobs", "module", "skill", "memory", "bash",
        ] {
            assert_eq!(
                shown.contains(name),
                name == "bash" || there.contains(&name),
                "{name} {used}"
            );
        }
    }
}

#[test]
fn a_tool_that_is_always_refused_is_not_offered() {
    let deny = RuleEngineOptions {
        rules: vec![PermissionRule::new(
            PermissionAction::Shell,
            PermissionPolicy::Deny,
        )],
        ..RuleEngineOptions::default()
    };
    let engine = RuleEngine::new(deny, None, None);
    let conditions = ToolConditions {
        permissions: Some(&engine),
        ..person()
    };
    let hidden = hidden("claude-opus-5", &conditions);
    assert!(hidden.contains("bash") && hidden.contains("batch_exec"));
    assert!(!hidden.contains("read"));
}

#[test]
fn the_browser_goes_away_with_the_network() {
    let mut browser = FakeTool::new("browser_open", "");
    browser.spec.group = Some("browser".into());
    let mut server = FakeTool::new("mcp_browser_open", "");
    server.spec.group = Some("browser".into());
    server.spec.source = ToolSource::Mcp;
    let tools = registry(vec![Arc::new(browser), Arc::new(server)]);
    let denied = |policy| {
        let rules = vec![PermissionRule::new(PermissionAction::Network, policy)];
        let options = RuleEngineOptions {
            rules,
            ..RuleEngineOptions::default()
        };
        let engine = RuleEngine::new(options, None, None);
        let conditions = ToolConditions {
            permissions: Some(&engine),
            ..person()
        };
        hidden_tool_specs(&*tools, "claude-opus-5", None, &conditions).contains("browser_open")
    };
    assert!(denied(PermissionPolicy::Deny));
    assert!(!denied(PermissionPolicy::Ask));
}

#[test]
fn line_hashes_are_only_shown_to_models_that_edit_by_them() {
    let dir = temp_dir();
    let mut edit = FakeTool::new("edit", "");
    edit.spec = ToolSpec::parse(&fl_base::schema!("tools/edit.json")).unwrap();
    let tools = registry(vec![Arc::new(edit)]);
    let mut options = session_options(&dir, Model::plain(), tools);
    let shown = |options: &fl_ports::SessionOptions| {
        let tools = run_tools(options, false, &person());
        let edit = tools.get("edit").unwrap();
        edit.spec().parameters["properties"]
            .get("hashEdits")
            .is_some()
    };
    options.model = "claude-opus-5".into();
    assert!(!shown(&options));
    options.model = "glm-5.3".into();
    assert!(shown(&options));
}
