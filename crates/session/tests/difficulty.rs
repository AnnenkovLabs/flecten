//! The mode of a chat over its runs: told once, kept, and told again after a compaction.

use std::collections::HashSet;
use std::sync::Arc;

use fl_events::command::RunCommand;
use fl_events::provider::ModelRequest;
use fl_events::{Command, EventKind};
use fl_proto::difficulty::Difficulty;

use crate::support::{Chat, Model, ended, said, text};

async fn run(chat: &Chat, prompt: &str, difficulty: Option<Difficulty>) {
    let command = RunCommand {
        prompt: prompt.into(),
        session_id: chat.session.session_id(),
        difficulty,
        ..RunCommand::default()
    };
    ended(chat.session.send(Command::Run(Box::new(command))).await);
}

fn headings(request: &ModelRequest) -> Vec<String> {
    let texts: Vec<_> = request.messages.iter().map(said).collect();
    let lines = texts.iter().flat_map(|text| text.lines());
    lines
        .filter_map(|line| line.strip_prefix("## Difficulty: "))
        .map(str::to_owned)
        .collect()
}

/// The mode of each run as the journal keeps it.
fn kept(chat: &Chat) -> Vec<Option<Difficulty>> {
    let mode = |event: fl_events::Event| match event.kind {
        EventKind::SessionStarted(started) => Some(started.difficulty),
        _ => None,
    };
    chat.events().into_iter().filter_map(mode).collect()
}

/// The same chat in a new process.
fn reopened(chat: &Chat, model: &Arc<Model>) -> Chat {
    let (id, history) = (chat.session.session_id(), chat.session.history());
    Chat::with(model, Vec::new(), |options, _| {
        options.session_id = id;
        options.context.window = 100_000;
        options.context.reserve = 1000;
        options.load_history = Some(Arc::new(move |_| {
            let history = history.clone();
            Box::pin(async move { Ok(history) })
        }));
    })
}

#[tokio::test]
async fn a_mode_is_told_once_and_kept_until_it_is_switched_off() {
    use Difficulty::{Cardinal, CrashTest, Flash, Standard};
    let model = Model::plain();
    let chat = Chat::new(&model);
    for (prompt, mode) in [
        ("Fix the login bug", Some(Cardinal)),
        ("Now the logout bug", Some(Cardinal)),
        ("And this one", None),
        ("Rename a variable", Some(Standard)),
        ("One more", Some(Standard)),
    ] {
        run(&chat, prompt, mode).await;
    }
    let requests = model.requests();
    assert!(
        said(&requests[0].messages[0]).starts_with("Fix the login bug\n\n## Difficulty: Cardinal")
    );
    assert_eq!(headings(&requests[2]), ["Cardinal"]);
    assert_eq!(headings(&requests[4]), ["Cardinal", "Standard"]);
    assert_eq!(
        kept(&chat),
        [Cardinal, Cardinal, Cardinal, Standard, Standard].map(Some)
    );

    let model = Model::plain();
    let plain = Chat::new(&model);
    run(&plain, "Hello", Some(Standard)).await;
    run(&plain, "Hello again", None).await;
    let last = &model.requests()[1];
    assert_eq!(
        (said(&last.messages[0]), said(&last.messages[2])),
        ("Hello".into(), "Hello again".into())
    );
    assert_eq!(kept(&plain), [None, None]);

    let model = Model::plain();
    let chat = Chat::new(&model);
    run(&chat, "First", Some(Flash)).await;
    let chat = reopened(&chat, &model);
    run(&chat, "Second", Some(Flash)).await;
    run(&chat, "Third", Some(CrashTest)).await;
    assert_eq!(headings(&model.requests()[1]), ["Flash"]);
    assert_eq!(headings(&model.requests()[2]), ["Flash", "Crash Test"]);
}

#[tokio::test]
async fn a_compaction_tells_the_mode_again_also_to_a_reopened_chat() {
    for (last, name) in [
        (Difficulty::UxOverthink, "UX Overthink"),
        (Difficulty::Standard, "Standard"),
    ] {
        let model = Model::new(|_, _, _| {
            Box::pin(async { Ok(text(&"A long report about the work. ".repeat(400))) })
        });
        let chat = reopened(&Chat::new(&model), &model);
        run(&chat, "Build a garage", Some(Difficulty::Cardinal)).await;
        run(&chat, "Paint it", Some(last)).await;
        run(&chat, "Continue", None).await;
        chat.send(Command::ContextCompact {
            focus: None,
            action: None,
        })
        .await
        .unwrap();
        let told = chat
            .events()
            .into_iter()
            .find_map(|event| match event.kind {
                EventKind::ContextCompacted(done) => Some(done.difficulty),
                _ => None,
            });
        assert_eq!(told, Some(Some(last)));
        let chat = reopened(&chat, &model);
        run(&chat, "Next", Some(last)).await;
        let request = model.requests().pop().unwrap();
        assert_eq!(headings(&request).last().unwrap(), name);
        assert_eq!(said(request.messages.last().unwrap()), "Next");
    }
}

#[tokio::test]
async fn every_mode_but_the_usual_one_has_words_of_its_own() {
    let modes = Difficulty::ALL
        .iter()
        .filter(|mode| **mode != Difficulty::Standard);
    let (mut texts, mut count) = (HashSet::new(), 0);
    for mode in modes {
        let model = Model::plain();
        run(&Chat::new(&model), "Task", Some(*mode)).await;
        texts.insert(said(&model.requests()[0].messages[0]));
        count += 1;
    }
    assert!(count > 3 && texts.len() == count);
}
