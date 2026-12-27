//! A chat opens from its journal, in the folder and on the computer it belongs to.

use std::path::Path;
use std::sync::{Arc, Mutex};

use fl_agent_services::{ChildRuntime, Translation};
use fl_base::{BoxFuture, Error, Result};
use fl_conversation::ChildAgents;
use fl_events::command::{QueueAdd, RunCommand};
use fl_events::{Command, Event, EventKind, ToolResult};
use fl_exec::sandbox::{
    NewSandbox, SandboxManager, SandboxManagerOptions, SandboxOwner, SandboxOwnerKind,
};
use fl_ports::testing::{FakeTool, tool_limits};
use fl_ports::{LineSessions, SessionHandle, SessionOptions, TimedEvent, Tool, ToolRegistry};
use fl_proto::session_state::SessionPhase;
use fl_tools_session::{Registry, RegistryOptions};
use serde_json::json;

use crate::support::*;

const NOTICE: &str = "# This chat came from another computer";

/// Tells the folder a call works in.
fn folder_tool() -> Arc<dyn Tool> {
    let mut tool = FakeTool::new("where", "");
    tool.answer = Arc::new(|_, context| {
        let folder = context.cwd.to_string_lossy().into_owned();
        Box::pin(async move { Ok(ToolResult::ok(folder)) })
    });
    Arc::new(tool)
}

fn started() -> Event {
    serde_json::from_value(json!({
        "type": "session.started", "sessionId": "chat", "provider": "local", "model": "main",
        "prompt": "Begin",
    }))
    .expect("an event")
}

#[tokio::test]
async fn a_run_that_died_with_the_program_opens_as_stopped() {
    for events in [vec![], vec![started()]] {
        let died = !events.is_empty();
        let project = Project::single(&script(vec![text("Hello.")]), Vec::new());
        lock(&project.logs.0).extend(events);
        let chat = project.open().await;
        let state = chat.session.peek().state.expect("a state");
        let phase = if died {
            SessionPhase::Stopped
        } else {
            SessionPhase::Idle
        };
        assert_eq!(state.phase, phase);
        assert_eq!(state.interrupted, died);
        chat.run("Hello").await;
    }
}

#[tokio::test]
async fn a_chat_that_moved_away_takes_no_turns_here() {
    let away = Switch::default();
    let moved = away.clone();
    let model = script(vec![text("Hello.")]);
    let mut project = Project::single(&model, Vec::new());
    project.opener.assert_stays = Arc::new(move |_, id| {
        assert_eq!(id, "chat");
        match moved.is_on() {
            true => Err(Error::invalid("This chat moved to the desk.")),
            false => Ok(()),
        }
    });
    let chat = project.open().await;
    chat.run("Hello").await;
    away.set(true);
    let run = Command::Run(Box::new(RunCommand {
        prompt: "Again".into(),
        ..RunCommand::default()
    }));
    let add = Command::QueueAdd(Box::new(QueueAdd {
        text: "Later".into(),
        ..QueueAdd::default()
    }));
    let remove = Command::QueueRemove { id: "a".into() };
    for command in [run, add, remove] {
        let refused = chat.send(command).await.unwrap_err();
        assert_eq!(refused.message, "This chat moved to the desk.");
    }
    assert!(chat.send(Command::Status).await.is_ok());
    assert_eq!(model.requests().len(), 1);
}

#[tokio::test]
async fn a_chat_from_another_computer_is_told_so_and_keeps_it_through_changes() {
    let model = script(vec![text("One."), text("Two."), text("Three.")]);
    let broken = Switch::default();
    let fails = broken.clone();
    let mut project = Project::single(&model, Vec::new());
    project.opener.moved_notice = Arc::new(move |_, _, _| match fails.is_on() {
        true => Err(Error::internal("The mark is damaged.")),
        false => Ok(Some(NOTICE.to_owned())),
    });
    let sections = Arc::new(Mutex::new("FIRST"));
    let shown = sections.clone();
    project.opener.sections = Arc::new(move || vec![lock(&shown).to_string().into()]);
    let chat = project.open().await;
    let change = |system: &'static str| {
        *lock(&sections) = system;
        chat.session
            .update(Box::new(move |options| options.system = system.into()));
    };
    chat.run("Hello").await;
    // The run waits for the prompt that is on its way.
    change("SECOND");
    chat.run("Again").await;
    // A prompt that cannot be made leaves the last one in force.
    broken.set(true);
    change("THIRD");
    chat.run("Once more").await;
    let requests = model.requests();
    for (index, section) in ["FIRST", "SECOND", "SECOND"].into_iter().enumerate() {
        let system = &requests[index].system;
        assert!(system.contains(NOTICE), "{system}");
        assert!(system.contains(section), "{index}: {system}");
    }
    let errors = chat.named("error");
    assert_eq!(errors.len(), 1);
    let EventKind::Error(error) = &errors[0] else {
        panic!("no error");
    };
    assert!(error.message.contains("The mark is damaged."));
}

fn git(folder: &Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .current_dir(folder)
        .output()
        .expect("git");
    assert!(output.status.success(), "git {args:?}: {output:?}");
}

/// Gives the chat `chat` a worktree of its own and tells its folder.
async fn sandbox_of(project: &Project) -> String {
    let repo = &*project.dir;
    git(repo, &["init", "--quiet"]);
    git(repo, &["commit", "--quiet", "--allow-empty", "-m", "first"]);
    let manager = SandboxManager::new(SandboxManagerOptions {
        project: repo.to_owned(),
        root: Some(repo.join(".flecten/trees")),
        ports: Some(repo.join(".flecten/ports")),
        trusted: None,
    });
    let owner = SandboxOwner {
        kind: SandboxOwnerKind::Chat,
        label: "Chat".to_owned(),
        session_id: Some("chat".to_owned()),
    };
    let created = manager
        .create(NewSandbox::new(owner))
        .await
        .expect("a sandbox");
    created.record.path
}

#[tokio::test]
async fn a_single_agent_works_in_the_worktree_of_its_chat() {
    let model = script(vec![call("w", "where", json!({})), text("Here.")]);
    let project = Project::single(&model, vec![folder_tool()]);
    let tree = sandbox_of(&project).await;
    let chat = project.open().await;
    chat.run("Where are you?").await;
    let results = chat.results(chat.named("tool.finished"), "where");
    assert_eq!(results[0].output, tree);
    assert!(model.requests()[0].system.contains(&tree));
}

#[tokio::test]
async fn both_halves_work_in_the_worktree_of_their_chat() {
    let talker = script(vec![start("Look."), text("I started."), summary("There.")]);
    let worker = work(vec![call("w", "where", json!({})), summary("Here.")]);
    let project = Project::new(&talker, &worker, vec![folder_tool()]);
    let tree = sandbox_of(&project).await;
    let chat = project.open().await;
    chat.run("Where are you?").await;
    until("the end", || chat.phase() == "accepted").await;
    let results = chat.results(chat.worker("tool.finished"), "where");
    assert_eq!(results[0].output, tree);
    for model in [&talker, &worker] {
        assert!(model.requests()[0].system.contains(&tree));
    }
}

/// The home of Lines with one line, whose chat is `line`.
struct OneLine(Mutex<Vec<(String, usize)>>);

impl LineSessions for OneLine {
    fn session_of(&self, session_id: Option<&str>) -> Result<String> {
        match session_id {
            None | Some("line") => Ok("line".to_owned()),
            Some(_) => Err(Error::invalid("Choose a Lines conversation.")),
        }
    }

    fn open(
        &self,
        session_id: &str,
        options: SessionOptions,
        events: Vec<TimedEvent>,
    ) -> BoxFuture<'static, Result<Arc<dyn SessionHandle>>> {
        assert_eq!(options.session_id.as_deref(), Some(session_id));
        lock(&self.0).push((session_id.to_owned(), events.len()));
        Box::pin(async { Err(Error::invalid("the line answers")) })
    }
}

#[tokio::test]
async fn in_the_home_of_lines_every_chat_is_that_of_a_line() {
    let lines = Arc::new(OneLine(Mutex::default()));
    let mut project = Project::single(&script(vec![]), Vec::new());
    let mut event = started();
    event.session_id = "line".to_owned();
    lock(&project.logs.0).push(event);
    project.opener.lines = Some(lines.clone());
    let opener = Arc::new(project.opener);
    for id in [None, Some("line")] {
        let refused = opener.open(id).await.err().expect("the answer of the line");
        assert_eq!(refused.message, "the line answers");
    }
    let foreign = opener.open(Some("other")).await.err().expect("a refusal");
    assert_eq!(foreign.message, "Choose a Lines conversation.");
    assert_eq!(
        *lock(&lines.0),
        [("line".to_owned(), 1), ("line".to_owned(), 1)]
    );
}

#[tokio::test]
async fn agents_of_a_project_are_offered_only_when_it_is_trusted() {
    let model = script(Vec::new());
    let project = Project::single(&model, Vec::new());
    let agents = project.dir.join(".flecten/agents");
    std::fs::create_dir_all(&agents).unwrap();
    let definition = "---\nname: gardener\ndescription: Waters the plants\n\
        allowed-tools:\n  - read\npermissions:\n  - action: read\n    policy: allow\n---\n\nWater.";
    std::fs::write(agents.join("gardener.md"), definition).unwrap();
    let trusted = Switch::default();
    let now = trusted.clone();
    let provider = model.clone();
    let make = project.opener.make_provider.clone();
    let builtin = fl_delegation::subagents::builtin_subagent_specs();
    let mut names: Vec<String> = builtin
        .iter()
        .flat_map(|spec| spec.allowed_tools.clone())
        .collect();
    names.push("task".to_owned());
    names.sort_unstable();
    names.dedup();
    let tools: Vec<Arc<dyn Tool>> = names
        .iter()
        .map(|name| Arc::new(FakeTool::new(name, "")) as Arc<dyn Tool>)
        .collect();
    let tools = Registry::new(tools, RegistryOptions::new(tool_limits()));
    let children = ChildAgents::new(ChildRuntime {
        cwd: project.dir.to_path_buf(),
        project_root: None,
        config: project.opener.config.clone(),
        provider: Arc::new(move || provider.clone()),
        make_provider: make.clone(),
        read_tool: project.opener.read_tool.clone(),
        tools: Arc::new(move || tools.clone() as Arc<dyn ToolRegistry>),
        trusted: Arc::new(move || now.is_on()),
        hooks: Arc::new(|_| Default::default()),
        dictionary: None,
        modules: None,
        memory: None,
        checkpoints: Arc::new(fl_checkpoints::CheckpointStore::new(&project.dir, None)),
        shell_checkpoints: Arc::new(|| None),
        boundary: Arc::new(Default::default),
        save_media: Arc::new(|_, _, _| Box::pin(async { Ok(Vec::new()) })),
        load_media: Arc::new(|_, _| Box::pin(async { Ok(Vec::new()) })),
        parts: project.opener.parts.session.clone(),
        translation: Translation::new(make, Arc::new(|_, _, _| unreachable!())),
    });
    for is_trusted in [false, true] {
        trusted.set(is_trusted);
        let subagents = children.subagents().unwrap();
        let task = subagents.tools.get("task").unwrap();
        let offers = task.spec().description.contains("Waters the plants");
        assert_eq!(offers, is_trusted);
        assert_eq!(
            subagents.runtime.registry.get("gardener").is_some(),
            is_trusted
        );
    }
}

#[tokio::test]
async fn a_new_chat_of_two_gets_an_id_before_its_first_run() {
    let project = Project::new(&script(vec![text("Hello.")]), &script(vec![]), Vec::new());
    let opener = Arc::new(project.opener);
    let session = opener.open(None).await.unwrap();
    let chat = Chat::listen(session, project.logs, project.dir);
    let id = chat.session.session_id().expect("an id");
    chat.run("Hello").await;
    let own = |event: &Event| event.session_id == id || event.kind.name() == "session.state";
    assert!(chat.events().iter().all(own));
    assert!(matches!(
        chat.named("session.started")[0],
        EventKind::SessionStarted(_)
    ));
}
