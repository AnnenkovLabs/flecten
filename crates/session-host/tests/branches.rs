use std::path::PathBuf;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex};

use fl_base::testing::{TempDir, temp_dir};
use fl_events::EventKind;
use fl_events::attachment::AttachmentSnapshot;
use fl_ports::{SessionLogs, SessionPool};
use fl_proto::message_branches::MessageVersion;
use fl_session_host::{
    AttachmentSource, MessageBranches, MessageEdit, MessageEditOptions, MessageHistory, Pool,
    SessionStorage,
};
use serde_json::json;

use crate::support::{event, record, storage, until};
use crate::world::{World, run, stop};

struct Chat {
    _dir: TempDir,
    world: Arc<World>,
    pool: Arc<Pool>,
    logs: Arc<SessionStorage>,
    branches: MessageBranches,
    prepared: Arc<Mutex<Vec<AttachmentSource>>>,
}

fn chat() -> Chat {
    let dir = temp_dir();
    let logs = storage(&dir);
    let world = World::new(Some(Arc::clone(&logs)), Vec::new());
    let pool = world.pool();
    let prepared = Arc::<Mutex<Vec<AttachmentSource>>>::default();
    let sources = Arc::clone(&prepared);
    let branches = MessageBranches {
        pool: Arc::clone(&pool) as _,
        logs: Arc::clone(&logs) as _,
        atlas: None,
        prepare: Arc::new(move |_id, source| {
            sources.lock().unwrap().push(source.clone());
            Box::pin(async move {
                Ok(match source {
                    AttachmentSource::Saved(snapshot) => snapshot,
                    AttachmentSource::Files { paths, .. } => AttachmentSnapshot {
                        blocks: paths
                            .iter()
                            .map(|path| format!("file {}", path.display()))
                            .collect(),
                        ..AttachmentSnapshot::default()
                    },
                })
            })
        }),
    };
    Chat {
        _dir: dir,
        world,
        pool,
        logs,
        branches,
        prepared,
    }
}

impl Chat {
    async fn say(&self, text: &str) {
        self.pool.send(run(Some("s"), text)).await.unwrap();
    }

    async fn read(&self) -> MessageHistory {
        self.branches.read("s").await.unwrap()
    }

    async fn edit(
        &self,
        message_id: &str,
        text: &str,
        options: MessageEditOptions,
    ) -> MessageHistory {
        let edit = MessageEdit {
            message_id: message_id.into(),
            text: text.into(),
            options,
            ..MessageEdit::default()
        };
        self.branches.edit("s".into(), edit).await.unwrap();
        until("the new run ended", || !self.pool.is_busy()).await;
        self.read().await
    }

    async fn select(&self, message_id: &str, variant: &str) -> MessageHistory {
        self.branches
            .select("s".into(), message_id.into(), variant.into())
            .await
            .unwrap()
    }
}

fn prompts(history: &MessageHistory) -> Vec<&str> {
    let prompts = history
        .events
        .iter()
        .filter_map(|event| match &event.event.kind {
            EventKind::SessionStarted(started) => Some(started.prompt.as_str()),
            _ => None,
        });
    prompts.collect()
}

fn names(version: &MessageVersion) -> Vec<&str> {
    let attachments = version.attachments.as_deref().unwrap();
    attachments
        .iter()
        .map(|attachment| attachment.name.as_str())
        .collect()
}

#[tokio::test]
async fn every_version_of_a_message_keeps_what_followed_it() {
    let chat = chat();
    for text in ["prefix  exact\n", "middle", "suffix"] {
        chat.say(text).await;
    }
    let first = chat.read().await;
    assert_eq!(prompts(&first), ["prefix  exact\n", "middle", "suffix"]);
    let middle = first.message_versions[1].clone();
    let original = middle.variants[0].clone();

    let edited = chat.edit(
        &middle.message_id,
        "middle revised  \n",
        MessageEditOptions::default(),
    );
    let edited = edited.await;
    assert_eq!(prompts(&edited), ["prefix  exact\n", "middle revised  \n"]);
    let kept = first.events.iter().position(|event| matches!(&event.event.kind, EventKind::SessionStarted(started) if started.prompt == "middle"));
    assert_eq!(
        edited.events[..kept.unwrap()],
        first.events[..kept.unwrap()]
    );
    let version = &edited.message_versions[1];
    assert_eq!((version.current, version.variants.len()), (2, 2));
    let revised = version.variants[1].clone();
    chat.say("suffix revised").await;

    let restored = chat.select(&middle.message_id, &original).await;
    assert_eq!(prompts(&restored), ["prefix  exact\n", "middle", "suffix"]);
    assert_eq!(restored.message_versions[1].current, 1);
    chat.say("continued").await;
    let resumed = chat.select(&middle.message_id, &revised).await;
    assert_eq!(
        prompts(&resumed),
        ["prefix  exact\n", "middle revised  \n", "suffix revised"]
    );

    let nested = &resumed.message_versions[2].message_id;
    let nested = chat
        .edit(nested, "suffix nested", MessageEditOptions::default())
        .await;
    assert_eq!(
        prompts(&nested),
        ["prefix  exact\n", "middle revised  \n", "suffix nested"]
    );
    let back = chat.select(&middle.message_id, &original).await;
    assert_eq!(
        prompts(&back),
        ["prefix  exact\n", "middle", "suffix", "continued"]
    );
    let third = chat
        .edit(
            &middle.message_id,
            "middle third",
            MessageEditOptions::default(),
        )
        .await;
    assert_eq!(prompts(&third), ["prefix  exact\n", "middle third"]);
    assert_eq!(third.message_versions[1].variants.len(), 3);
}

#[tokio::test]
async fn a_history_that_cannot_change_stays_as_it_was() {
    let chat = chat();
    chat.say("one").await;
    let message = chat.read().await.message_versions[0].clone();
    let edit = |id: &str| MessageEdit {
        message_id: id.into(),
        text: "two".into(),
        ..MessageEdit::default()
    };
    let unknown = chat
        .branches
        .edit("s".into(), edit("m_missing"))
        .await
        .unwrap_err();
    assert_eq!(
        unknown.message,
        "Message is no longer on the selected conversation branch"
    );
    let variant = chat
        .branches
        .select("s".into(), message.message_id.clone(), "v_missing".into());
    assert_eq!(
        variant.await.unwrap_err().message,
        "Unknown message variant"
    );

    *chat.world.refuses.lock().unwrap() = Some("no model".into());
    let failed = chat
        .branches
        .edit("s".into(), edit(&message.message_id))
        .await
        .unwrap_err();
    assert_eq!(failed.message, "no model");
    *chat.world.refuses.lock().unwrap() = None;
    let history = chat.read().await;
    assert_eq!(
        (prompts(&history), history.message_versions[0].current),
        (vec!["one"], 1)
    );

    chat.world.asks.store(true, SeqCst);
    let working = tokio::spawn(chat.pool.send(run(Some("s"), "more")));
    until("the chat works", || chat.pool.busy("s")).await;
    let busy = chat
        .branches
        .edit("s".into(), edit(&message.message_id))
        .await
        .unwrap_err();
    assert!(
        busy.message.starts_with("Finish or stop the current work"),
        "{busy}"
    );
    chat.pool.send(stop(Some("s"))).await.unwrap();
    working.await.unwrap().unwrap();
    chat.world.asks.store(false, SeqCst);
    chat.say("still works").await;
}

#[tokio::test]
async fn an_edit_keeps_replaces_or_drops_what_the_message_carried() {
    let chat = chat();
    let picture = "a".repeat(64);
    let snapshot = json!({
        "media": [{ "id": picture, "mediaType": "image/png", "bytes": 5, "name": "shot.png" }],
        "blocks": ["old text"],
        "entries": [
            { "name": "shot.png", "kind": "image", "size": 5, "mediaIndexes": [0], "blockIndexes": [] },
            { "name": "notes.txt", "kind": "file", "size": 8, "mediaIndexes": [], "blockIndexes": [0] },
        ],
    });
    let start = event(json!({
        "type": "session.started", "sessionId": "s", "provider": "p", "model": "m",
        "prompt": "look", "attachmentSnapshot": snapshot, "voiceShare": 70,
    }));
    let answer = crate::support::answered("s", "seen");
    record(&chat.logs, [start, answer, crate::support::finished("s")]).await;
    let message = chat.read().await.message_versions[0].clone();
    assert_eq!(names(&message), ["shot.png", "notes.txt"]);

    let same = chat
        .edit(&message.message_id, "look", MessageEditOptions::default())
        .await;
    let saved = same.message_versions[0].attachments.clone().unwrap();
    assert_eq!(names(&same.message_versions[0]), ["shot.png", "notes.txt"]);
    let EventKind::SessionStarted(started) = &same.events[0].event.kind else {
        panic!()
    };
    assert_eq!(
        started.voice_share,
        Some(70),
        "the same words were dictated as much"
    );

    let options = MessageEditOptions {
        attachments: Some(vec!["/new.txt".into()]),
        retained_attachments: Some(vec![saved[1].id.clone()]),
        ..MessageEditOptions::default()
    };
    let mixed = chat.edit(&message.message_id, "look here", options).await;
    let EventKind::SessionStarted(started) = &mixed.events[0].event.kind else {
        panic!()
    };
    let sent = started.attachment_snapshot.as_ref().unwrap();
    assert!(sent.media.is_empty());
    assert!(sent.blocks.iter().any(|block| block == "old text"));
    assert!(sent.blocks.iter().any(|block| block.contains("/new.txt")));
    assert_eq!(started.voice_share, None);
    let read = chat.prepared.lock().unwrap().iter().any(|source| {
        matches!(source, AttachmentSource::Files { paths, .. } if *paths == [PathBuf::from("/new.txt")])
    });
    assert!(read);

    let unknown = MessageEditOptions {
        retained_attachments: Some(vec!["other".into()]),
        ..MessageEditOptions::default()
    };
    let edit = MessageEdit {
        message_id: message.message_id.clone(),
        text: "look".into(),
        options: unknown,
        ..MessageEdit::default()
    };
    let refused = chat.branches.edit("s".into(), edit).await.unwrap_err();
    assert!(
        refused.message.contains("Unknown saved attachment"),
        "{refused}"
    );
    let before = chat.logs.envelopes("s").await.unwrap().len();
    let none = MessageEditOptions {
        attachments: Some(Vec::new()),
        retained_attachments: Some(Vec::new()),
        ..MessageEditOptions::default()
    };
    let cleared = chat.edit(&message.message_id, "look", none).await;
    assert_eq!(
        cleared.message_versions[0].attachments.as_deref(),
        Some(&[][..])
    );
    assert!(chat.logs.envelopes("s").await.unwrap().len() > before);
}
