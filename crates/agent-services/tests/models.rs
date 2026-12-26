//! The model of a chat, the frozen prompts and the titles.

use std::sync::Arc;

use fl_agent_services::{
    PromptStability, SessionModels, SystemPrompt, SystemPromptInput, build_title_input,
    collect_title_context, loop_limits, system_prompt,
};
use fl_events::Event;
use fl_events::event::RunRole;
use fl_ports::{ModelSelection, PromptTextPart, ToolLoading, ToolRegistry, ToolSource};
use fl_proto::model_choice::ModelChoice;
use fl_tools_session::{Registry, RegistryOptions};
use serde_json::json;

use crate::support::{Logs, config, source};

fn choice(model: &str) -> ModelChoice {
    ModelChoice {
        provider: "local".into(),
        model: model.into(),
        reasoning: None,
        variant: None,
    }
}

#[test]
fn a_streak_of_failures_brings_a_reminder_unless_it_is_switched_off() {
    let mut config = config();
    assert!(loop_limits(&config).step_reflection);
    config.loop_.step_reflection = Some(false);
    assert!(!loop_limits(&config).step_reflection);
}

#[tokio::test]
async fn a_chat_keeps_its_model_across_restarts() {
    let logs = Arc::new(Logs::default());
    let models = SessionModels::new(logs.clone(), source(config()));
    models.note(
        &Event::parse(json!({"type": "session.started", "sessionId": "s",
        "provider": "local", "model": "cheap", "prompt": "hi"}))
        .unwrap(),
    );
    assert_eq!(models.config(Some("s")).model, "cheap");
    assert_eq!(models.config(Some("new")).model, "main");
    models.select("s", choice("blind")).await.unwrap();
    assert_eq!(models.config(Some("s")).model, "blind");

    let reopened = SessionModels::new(logs, source(config()));
    reopened.load("s").await.unwrap();
    assert_eq!(reopened.choice("s"), Some(choice("blind")));
    assert!(reopened.load("../x").await.is_err());
    assert_eq!(models.parse("local/cheap").unwrap(), choice("cheap"));
    assert!(models.parse("cheap").is_err());
}

fn prompt(text: &str) -> Arc<SystemPrompt> {
    Arc::new(SystemPrompt {
        system: text.into(),
        system_parts: Arc::default(),
        stamp: Default::default(),
    })
}

#[test]
fn a_role_keeps_its_prompt_until_the_text_or_the_folder_changes() {
    let limits = fl_ports::testing::tool_limits();
    let tools: Arc<dyn ToolRegistry> = Registry::new(Vec::new(), RegistryOptions::new(limits));
    let mut stability = PromptStability::default();
    let first = prompt("a");
    let kept = |s: &mut PromptStability, next: &Arc<SystemPrompt>, folder: &str| {
        s.stabilize_role(
            Some("s"),
            RunRole::Worker,
            next.clone(),
            tools.as_ref(),
            false,
            folder,
        )
    };
    assert!(Arc::ptr_eq(&kept(&mut stability, &first, "/p"), &first));
    let same = prompt("a");
    assert!(Arc::ptr_eq(&kept(&mut stability, &same, "/p"), &first));
    assert!(Arc::ptr_eq(&kept(&mut stability, &same, "/q"), &same));
    assert!(!stability.begin_refresh(&first, tools.as_ref(), false));
    assert!(stability.begin_refresh(&prompt("b"), tools.as_ref(), false));
}

#[test]
fn titles_are_asked_with_the_last_five() {
    let events: Vec<Event> = (1..=6)
        .map(|n| {
            Event::parse(
                json!({"type": "session.started", "sessionId": "s", "provider": "p",
                "model": "m", "prompt": format!("p{n}")}),
            )
            .unwrap()
        })
        .collect();
    let context = collect_title_context(&events.iter().collect::<Vec<_>>(), "p6");
    assert_eq!(context.prompts.len(), 6);
    let input = build_title_input(&context.prompts, &context.summaries);
    assert!(input.starts_with("User prompts:\n1. p2\n"));
    assert!(input.ends_with("5. p6"));
}

#[test]
fn a_new_map_of_the_repository_reaches_new_chats_only() {
    let limits = fl_ports::testing::tool_limits();
    let tools: Arc<dyn ToolRegistry> = Registry::new(Vec::new(), RegistryOptions::new(limits));
    let prompt = |map: &str| {
        let part = |text: &str, dynamic, session_frozen| PromptTextPart {
            text: text.into(),
            dynamic,
            session_frozen,
            ..PromptTextPart::default()
        };
        Arc::new(SystemPrompt {
            system: format!("STATIC\n\n{map}\n\n# Environment").into(),
            system_parts: Arc::new(vec![
                part("STATIC", false, false),
                part(map, false, true),
                part("# Environment", true, false),
            ]),
            stamp: Default::default(),
        })
    };
    let (old, new) = (prompt("- a.ts"), prompt("- a.ts\n- b.ts"));
    let mut stability = PromptStability::new(Some((&old, tools.as_ref())));
    let started = Event::parse(json!({"type": "session.started", "sessionId": "s",
        "provider": "p", "model": "m", "prompt": "hi"}));
    stability.note(&started.unwrap(), &old);
    assert!(!stability.begin_refresh(&new, tools.as_ref(), false));
    for (chat, expected) in [("s", &old), ("new", &new)] {
        let found = stability.resolve(Some(chat), new.clone(), false);
        assert!(Arc::ptr_eq(&found, expected), "{chat}");
    }
    for next in [&old, &new] {
        let worker = RunRole::Worker;
        let kept =
            stability.stabilize_role(Some("s"), worker, next.clone(), tools.as_ref(), false, "/p");
        assert!(Arc::ptr_eq(&kept, &old));
    }
}

#[tokio::test]
async fn weaker_models_read_what_the_waiting_groups_are_for() {
    use fl_ports::testing::FakeTool;
    let tool = |name: &str, group: &str, source: ToolSource, loading: Option<ToolLoading>| {
        let mut tool = FakeTool::new(name, "");
        tool.spec.description = format!("Secret description of {name}. More.");
        tool.spec.group = Some(group.into());
        tool.spec.source = source;
        tool.spec.loading = loading;
        Arc::new(tool) as Arc<dyn fl_ports::Tool>
    };
    let waiting = || {
        vec![
            tool(
                "worktree_create",
                "worktree",
                ToolSource::Builtin,
                Some(ToolLoading::Common),
            ),
            tool(
                "schedule_list",
                "schedule",
                ToolSource::Builtin,
                Some(ToolLoading::Rare),
            ),
            tool("mcp_docs_find", "docs", ToolSource::Mcp, None),
        ]
    };
    let dir = fl_base::testing::temp_dir();
    let section = |model: &'static str, tools: Vec<Arc<dyn fl_ports::Tool>>| {
        let mut config = config();
        config.model = model.into();
        config.context.window = 200_000;
        let mut options = RegistryOptions::new(fl_ports::testing::tool_limits());
        options.deferred = true;
        let input = SystemPromptInput::new(
            dir.to_path_buf(),
            Arc::new(config),
            Registry::new(tools, options),
        );
        async move { system_prompt(input).await.unwrap().system }
    };
    let weaker = section("llama-3-70b", waiting()).await;
    assert!(weaker.contains("`tool_search` lists the names"));
    // A connected server first, then the groups of the app; nothing a server wrote gets in.
    let docs = "- docs, a connected server, for example `mcp_docs_find`.";
    let schedule = "- schedule, for example `schedule_list`: Secret description of schedule_list.";
    assert!(weaker.contains(&format!("{docs}\n{schedule}")), "{weaker}");
    assert!(!weaker.contains("- worktree"));
    let frontier = section("claude-opus-5", waiting()).await;
    assert!(frontier.contains("`tool_search` lists the names"));
    assert!(!frontier.contains("connected server"));
    let plain = section("llama-3-70b", vec![Arc::new(FakeTool::new("read", ""))]).await;
    assert!(!plain.contains("`tool_search` lists the names"));
}
