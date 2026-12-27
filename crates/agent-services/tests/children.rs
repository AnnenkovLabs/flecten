//! A subagent run from end to end, its report, its sandbox note and the role catalog.

use std::path::Path;
use std::sync::{Arc, Mutex};

use fl_agent_services::{
    ChildRuntime, Translation, app_subagents, note_sandbox, subagent_child_runner,
    subagent_tool_catalog, wants_isolation,
};
use fl_base::testing::temp_dir;
use fl_base::{Abort, BoxFuture, Result};
use fl_delegation::subagents::builtin_subagent_specs;
use fl_events::message::AssistantMessage;
use fl_events::subagent::{SubagentBudget, SubagentChildResult};
use fl_events::{Message, ToolResult};
use fl_ports::testing::{FakeTool, MemoryReads, ScriptedProvider, tool_turn};
use fl_ports::{
    DiagnosticItem, DiagnosticSnapshot, FileDiagnostics, LoopResult, LoopStop,
    SubagentChildRequest, Tool, ToolRegistry,
};
use fl_session::{AgentRun, SessionParts};
use fl_tools_session::{Registry, RegistryOptions};
use serde_json::{Value, json};

use crate::support::{config, make, source};

struct NoDiagnostics;

impl FileDiagnostics for NoDiagnostics {
    fn before_write<'a>(
        &'a self,
        _: &'a [std::path::PathBuf],
        _: Abort,
    ) -> BoxFuture<'a, Result<DiagnosticSnapshot>> {
        Box::pin(async { Ok(DiagnosticSnapshot::default()) })
    }

    fn after_write<'a>(
        &'a self,
        _: &'a [std::path::PathBuf],
        _: DiagnosticSnapshot,
        _: Abort,
    ) -> BoxFuture<'a, Result<Vec<DiagnosticItem>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn drain_pending(&self) -> Vec<DiagnosticItem> {
        Vec::new()
    }

    fn warmup(&self, _: &[std::path::PathBuf]) {}

    fn inspect_file<'a>(
        &'a self,
        _: &'a Path,
        _: bool,
        _: Abort,
    ) -> BoxFuture<'a, Result<Option<Vec<DiagnosticItem>>>> {
        Box::pin(async { Ok(None) })
    }

    fn query_lsp<'a>(
        &'a self,
        _: &'a Path,
        _: &'a str,
        _: fl_base::json::JsonObject,
        _: Abort,
    ) -> BoxFuture<'a, Result<Value>> {
        Box::pin(async { Ok(Value::Null) })
    }

    fn dispose(&self) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }
}

/// A loop that answers every task with `answer` and keeps what the session offered it.
fn parts(answer: &str, offered: Arc<Mutex<Vec<String>>>) -> SessionParts {
    parts_ended(answer, offered, LoopStop::End)
}

fn parts_ended(
    answer: &str,
    offered: Arc<Mutex<Vec<String>>>,
    stop_reason: LoopStop,
) -> SessionParts {
    let answer = answer.to_owned();
    SessionParts {
        run_agent: Arc::new(move |agent: AgentRun| {
            let answer = answer.clone();
            let offered = offered.clone();
            Box::pin(async move {
                let options = agent.options;
                let names = options.base.tools.specs().into_iter().map(|spec| spec.name);
                offered.lock().unwrap().extend(names);
                options.history.push(Message::user(agent.prompt));
                options.history.push(Message::Assistant(AssistantMessage {
                    content: answer,
                    ..AssistantMessage::default()
                }));
                Ok(LoopResult {
                    stop_reason,
                    summary: String::new(),
                    turns: 1,
                    usage: Default::default(),
                    done: None,
                    last_text: String::new(),
                    messages: options.history.messages().to_vec(),
                })
            })
        }),
        run_surface_call: Arc::new(|_| Box::pin(async { Ok(None::<ToolResult>) })),
        hooks: Arc::new(|_, _| unreachable!("no hooks are configured")),
        language: Arc::new(|_| unreachable!("translation is off")),
        terminals: Arc::new(|_| {
            Arc::new(fl_exec::TerminalManager::new(
                fl_exec::default_terminal_settings(),
            ))
        }),
        diagnostics: Arc::new(|_| Arc::new(NoDiagnostics)),
        reads: Arc::new(|| Arc::new(MemoryReads::default())),
    }
}

fn tools(names: &[&str]) -> Arc<dyn ToolRegistry> {
    let list: Vec<Arc<dyn Tool>> = names
        .iter()
        .map(|name| Arc::new(FakeTool::new(name, "ok")) as Arc<dyn Tool>)
        .collect();
    Registry::new(list, RegistryOptions::new(fl_ports::testing::tool_limits()))
}

fn runtime(cwd: &Path, provider: &Arc<ScriptedProvider>, parts: SessionParts) -> ChildRuntime {
    let provider_now = provider.clone();
    ChildRuntime {
        cwd: cwd.to_owned(),
        project_root: Some(None),
        config: source(config()),
        provider: Arc::new(move || provider_now.clone() as _),
        make_provider: make(provider),
        read_tool: Arc::new(|_| Arc::new(FakeTool::new("read", "ok"))),
        tools: Arc::new(|| tools(&["read", "grep", "task", "chats", "write"])),
        trusted: Arc::new(|| false),
        hooks: Arc::new(|_| Default::default()),
        dictionary: None,
        modules: None,
        memory: None,
        checkpoints: Arc::new(fl_checkpoints::CheckpointStore::new(cwd, None)),
        shell_checkpoints: Arc::new(|| None),
        boundary: Arc::new(Default::default),
        save_media: Arc::new(|_, _, _| Box::pin(async { Ok(Vec::new()) })),
        load_media: Arc::new(|_, _| Box::pin(async { Ok(Vec::new()) })),
        parts,
        translation: Translation::new(make(provider), Arc::new(|_, _, _| unreachable!())),
    }
}

pub fn request(signal: Abort) -> SubagentChildRequest {
    let spec = builtin_subagent_specs().into_iter().next().unwrap();
    SubagentChildRequest {
        allowed_tools: vec!["read".into(), "grep".into(), "task".into(), "chats".into()],
        spec: Arc::new(spec),
        session_id: Some("child".into()),
        system_prompt: "Explore.".into(),
        messages: vec![Message::user("Look around.".into())],
        permissions: Vec::new(),
        budget: SubagentBudget::default(),
        parent_context: None,
        signal,
        task_budget: None,
        parent_model: None,
        flash: false,
        clock: None,
        chat: None,
        on_event: None,
        parent_permissions: None,
        parent_approvals: None,
        approval_session_id: None,
        ignores_project_rules: false,
        reports_when_cut: false,
        permission_intent: None,
        parent_authorize: None,
        parent_folder: None,
    }
}

#[tokio::test]
async fn a_child_has_no_app_tools_and_its_report_is_put_into_shape() {
    let dir = temp_dir();
    let report = json!({"summary": "Done.", "findings": [], "files": []});
    let provider = ScriptedProvider::new(vec![tool_turn(1, &[("submit_report", report)])]);
    let offered = Arc::new(Mutex::new(Vec::new()));
    let run = subagent_child_runner(runtime(
        &dir,
        &provider,
        parts("not a report", offered.clone()),
    ));
    let result = run(request(Abort::new())).await.unwrap();
    assert_eq!(*offered.lock().unwrap(), ["read", "grep"]);
    let sent = provider.requests();
    assert_eq!(sent.len(), 1, "{:?}", result.error);
    assert_eq!(sent[0].tools[0].name, "submit_report");
    assert_eq!(result.turns, Some(2));
}

#[tokio::test]
async fn a_child_without_budget_still_reports_when_asked_to() {
    let dir = temp_dir();
    for (reports_when_cut, error) in [(true, None), (false, Some("budget"))] {
        let report = json!({
            "summary": "Half of it.", "findings": [], "files": [], "openQuestions": [],
        });
        let provider = ScriptedProvider::new(vec![tool_turn(1, &[("submit_report", report)])]);
        let parts = parts_ended("so far", Arc::default(), LoopStop::Budget);
        let run = subagent_child_runner(runtime(&dir, &provider, parts));
        let mut asked = request(Abort::new());
        asked.budget.max_tokens = Some(1);
        asked.reports_when_cut = reports_when_cut;
        let result = run(asked).await.unwrap();
        assert_eq!(
            result.error.is_some(),
            error.is_some(),
            "{:?}",
            result.error
        );
        assert_eq!(result.text.contains("Half of it."), reports_when_cut);
    }
}

#[tokio::test]
async fn a_cancelled_child_calls_no_model() {
    let dir = temp_dir();
    let provider = ScriptedProvider::new(Vec::new());
    let run = subagent_child_runner(runtime(&dir, &provider, parts("", Arc::default())));
    let signal = Abort::new();
    signal.cancel();
    let result = run(request(signal)).await.unwrap();
    assert_eq!(result.error.as_deref(), Some("Subagent was cancelled."));
    assert!(provider.requests().is_empty());
}

#[test]
fn the_sandbox_note_keeps_a_report_valid() {
    let result = |text: &str| SubagentChildResult {
        text: text.into(),
        ..Default::default()
    };
    let noted = note_sandbox(result(r#"{"summary":"a","n":1}"#), Some("where"));
    assert_eq!(noted.text, r#"{"summary":"a\n\nwhere","n":1}"#);
    assert_eq!(
        note_sandbox(result("broken"), Some("where")).text,
        "broken\n\nwhere"
    );
    assert_eq!(note_sandbox(result(""), Some("where")).text, "where");
    let spec = builtin_subagent_specs().into_iter().next().unwrap();
    let mut config = config();
    config.sandboxes = serde_json::from_value(json!({"subagents": true})).unwrap();
    assert!(
        !wants_isolation(&spec, &config),
        "a reader needs no worktree"
    );
}

#[tokio::test]
async fn the_task_tool_lists_the_roles_once() {
    let dir = temp_dir();
    let tools = tools(&[
        "task",
        "read",
        "media_read",
        "grep",
        "glob",
        "lsp",
        "web_fetch",
        "write",
        "edit",
        "apply_patch",
        "bash",
        "terminal",
        "jobs",
        "todo",
    ]);
    let run: fl_ports::SubagentChildRunner =
        Arc::new(|_| Box::pin(async { Ok(SubagentChildResult::default()) }));
    let runtime = app_subagents(&dir, false, tools.clone(), run, &[]).unwrap();
    let listed = subagent_tool_catalog(subagent_tool_catalog(tools, &runtime), &runtime);
    let task = listed.get("task").unwrap();
    let description = &task.spec().description;
    assert_eq!(description.matches("Available subagents:").count(), 1);
    assert!(description.contains("\n- {\"id\": \"explore\", \"description\": \""));
}
