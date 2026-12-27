//! What the two halves of a chat share and what each has for itself.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use fl_base::paths::session_paths;
use fl_events::command::RunCommand;
use fl_events::event::RunRole;
use fl_events::{ImagePart, Message, ToolResult};
use fl_ports::testing::{FakeTool, tool_limits};
use fl_ports::{ReadTracker, Tool};
use fl_store::attachments::{load_session_media, save_media_with_limit, save_session_media};
use fl_tools_session::{Registry, RegistryOptions};
use serde_json::json;

use crate::support::*;

const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/l9sAAAAASUVORK5CYII=";

/// Remembers which read tracker each role reads with.
fn reader(seen: &Arc<Mutex<Vec<Arc<dyn ReadTracker>>>>) -> Arc<dyn Tool> {
    let seen = seen.clone();
    let mut tool = FakeTool::new("glob", "");
    tool.spec.roles = vec![RunRole::Talker, RunRole::Worker];
    tool.answer = Arc::new(move |_, context| {
        lock(&seen).push(context.reads.clone());
        Box::pin(async { Ok(ToolResult::ok("found".to_owned())) })
    });
    Arc::new(tool)
}

#[tokio::test]
async fn each_half_keeps_its_own_reads_and_a_limit_of_the_talker_is_not_one_of_the_worker() {
    let glob = |id: &str| call(id, "glob", json!({}));
    let talker = script(vec![
        glob("a"),
        start("Look."),
        text("I look."),
        text("Seen."),
        glob("b"),
        start("Look again."),
        text("I look."),
        text("Seen."),
    ]);
    let worker = work(vec![
        glob("c"),
        call("d", "bash", json!({})),
        summary("Seen."),
        glob("e"),
        summary("Seen."),
    ]);
    let seen = Arc::default();
    let project = Project::new(&talker, &worker, Vec::new());
    let mut rights = RegistryOptions::new(tool_limits());
    // As a skill of the Talker narrows his tools: by the session that loaded it.
    rights.authorize = Some(Arc::new(|tool, context| {
        let limited = &*context.session_id == "chat" && tool.spec().name == "bash";
        limited.then(|| "Not with this skill.".to_owned())
    }));
    let skill = tool_of("skill", &[RunRole::Talker, RunRole::Worker]);
    let bash = tool_of("bash", &[RunRole::Talker, RunRole::Worker]);
    lock(&project.options).tools = Registry::new(vec![reader(&seen), skill, bash], rights);
    let chat = project.open().await;
    chat.run("Look").await;
    until("the first work", || chat.phase() == "accepted").await;
    until("the chat rests", || !chat.session.is_busy()).await;
    chat.session
        .update(Box::new(|options| options.max_output_tokens = 999));
    chat.run("Look again").await;
    until("both works", || lock(&seen).len() == 4).await;
    until("the chat rests", || !chat.session.is_busy()).await;
    let seen = lock(&seen);
    let is = |a: usize, b: usize| Arc::ptr_eq(&seen[a], &seen[b]);
    assert!(!is(0, 1), "the Worker reads for himself");
    assert!(is(0, 2) && is(1, 3), "and both remember it");
    let commands = chat.results(chat.worker("tool.finished"), "bash");
    assert!(commands[0].ok, "{:?}", commands[0].error);
    for model in [&talker, &worker] {
        assert!(offered(&model.requests()[0]).contains(&"skill".to_owned()));
    }
}

#[tokio::test]
async fn pictures_reach_the_worker_from_the_chat_also_when_their_file_is_gone() {
    let release = Gate::new();
    // The copy that the chat keeps, and a file that goes away.
    let places = Arc::<Mutex<(PathBuf, PathBuf)>>::default();
    let known = places.clone();
    let talker = Model::new(move |number, _, _| {
        let hand = |operation: &str, path: &str, words: &str| {
            let mut args = json!({ "operation": operation, "attachments": [
                { "path": path, "comment": words },
            ] });
            let field = if operation == "start" {
                "task"
            } else {
                "message"
            };
            args[field] = "Build it as the picture shows.".into();
            call(operation, "worker", args)
        };
        let (copy, side) = lock(&known).clone();
        let turn = match number {
            1 => hand("start", &copy.to_string_lossy(), "Match the header."),
            3 => {
                // The session has the picture by now.
                std::fs::remove_file(side).unwrap();
                hand("steer", "side.png", "Keep the sidebar narrow.")
            }
            _ => text("I am on it."),
        };
        Box::pin(async move { Ok(turn) })
    });
    let worker = work(vec![call("w", "wait", json!({})), summary("Built.")]);
    let tools = vec![gated_tool("wait", &release, RunRole::Worker)];
    let project = Project::new(&talker, &worker, tools);
    let dir = project.dir.to_path_buf();
    {
        let mut options = lock(&project.options);
        options.modalities = Some(Arc::new(vec!["text".into(), "image".into()]));
        let cwd = dir.clone();
        options.save_media = Some(Arc::new(move |id, parts, limit| {
            save_media_with_limit(&cwd, &id, parts, limit)
        }));
        let cwd = dir.clone();
        options.load_media = Some(Arc::new(move |id, refs| {
            load_session_media(&cwd, &id, refs)
        }));
    }
    let saved = ImagePart {
        media_type: "image/png".into(),
        data: PNG.into(),
        name: Some("mock.png".into()),
        inline: Some(fl_proto::inline_images::InlineImage {
            start: 0,
            path: "mock.png".into(),
            label: Some("Image 1".into()),
            adjacent: None,
        }),
        path: None,
        at_seconds: None,
        estimated_tokens: None,
    };
    let saved = save_session_media(&dir, "chat", vec![saved]).await.unwrap();
    let folder = session_paths(&dir, "chat").unwrap().attachments;
    let copy = folder.join(format!("{}.bin", saved[0].id));
    for name in ["mock.png", "side.png"] {
        std::fs::copy(&copy, dir.join(name)).unwrap();
    }
    *lock(&places) = (copy, dir.join("side.png"));

    let chat = project.open().await;
    let run = |prompt: &str, file: &str| {
        chat.start(RunCommand {
            prompt: prompt.into(),
            attachments: Some(vec![file.into()]),
            ..RunCommand::default()
        })
    };
    run("Build this", "mock.png").await.unwrap();
    until("the work", || !chat.worker("tool.started").is_empty()).await;
    run("And the sidebar", "side.png").await.unwrap();
    release.cancel();
    until("the end", || chat.phase() == "accepted").await;
    let with_words = |words: &str| {
        let request = worker.requests().pop().unwrap();
        let messages = request.messages.iter();
        let mut own = messages.filter_map(|message| match message {
            Message::User(message) if message.content.contains(words) => Some(message.clone()),
            _ => None,
        });
        own.next().expect("the words")
    };
    for words in ["Match the header.", "Keep the sidebar narrow."] {
        let message = with_words(words);
        let images = message.images.expect("a picture");
        let kinds: Vec<_> = images.iter().map(|image| &*image.media_type).collect();
        assert_eq!(kinds, ["image/png"], "{words}");
        // The place of a picture belongs to the text it was pasted into.
        assert!(images.iter().all(|image| image.inline.is_none()), "{words}");
        assert!(message.content.contains("# Attached files"));
    }
}
