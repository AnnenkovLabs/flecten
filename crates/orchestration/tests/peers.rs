use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::BoxFuture;
use fl_base::testing::TempDir;
use fl_base::time::{iso, now_ms};
use fl_checkpoints::CheckpointStore;
use fl_events::{Command, EventKind, RunStopReason, ToolResult};
use fl_exec::sandbox::{
    NewSandbox, SandboxManager, SandboxManagerOptions, SandboxOwner, SandboxOwnerKind,
};
use fl_orchestration::{PeerDeps, PeerService};
use fl_ports::{
    CheckpointCapture, Checkpoints, FileImage, HistoryQuery, Peers, Readable, SessionPeek,
};
use fl_proto::actor::Actor;
use serde_json::json;

use crate::support::{
    Fake, MINUTE, config, folder, lock, repository, signal, started, summary, until,
};

struct Setup {
    cwd: TempDir,
    fake: Fake,
    peers: PeerService,
    planning: Arc<Mutex<bool>>,
}

fn setup(chats: &[&str]) -> Setup {
    let cwd = folder();
    repository(&cwd, &[("x.ts", "one\ntwo\nthree\n"), ("y.ts", "a\n")]);
    let fake = Fake::new(&cwd, config(&cwd.join("sandboxes")));
    lock(&fake.0.chats).extend(chats.iter().map(|id| summary(id)));
    let planning = Arc::new(Mutex::new(false));
    let plan = Arc::clone(&planning);
    let peers = PeerService::new(PeerDeps {
        cwd: cwd.to_path_buf(),
        pool: Arc::new(fake.clone()),
        logs: Arc::new(fake.clone()),
        planning: Arc::new(move |_| *lock(&plan)),
    });
    Setup {
        cwd,
        fake,
        peers,
        planning,
    }
}

fn image(text: &str) -> Option<FileImage> {
    Some(FileImage {
        content: text.as_bytes().to_vec(),
        mode: None,
    })
}

/// What an edit tool leaves behind: the file written and its checkpoint.
async fn edit(cwd: &Path, chat: &str, path: &str, before: &str, after: &str) {
    capture(cwd, chat, path, before, after, CheckpointCapture::default()).await;
}

async fn capture(
    cwd: &Path,
    chat: &str,
    path: &str,
    before: &str,
    after: &str,
    more: CheckpointCapture,
) {
    std::fs::write(cwd.join(path), after).unwrap();
    let tool = if more.command.is_some() {
        "bash"
    } else {
        "edit"
    };
    let capture = CheckpointCapture {
        paths: vec![path.to_owned()],
        label: format!("edit {path}"),
        tool: tool.to_owned(),
        session_id: Some(chat.to_owned()),
        before: [(path.to_owned(), image(before))].into(),
        after: Some([(path.to_owned(), image(after))].into()),
        ..more
    };
    CheckpointStore::new(cwd, None)
        .capture(capture, signal())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(5)).await;
}

impl Setup {
    fn busy(&self, chat: &str) {
        lock(&self.fake.0.busy).insert(chat.to_owned());
    }

    async fn who(
        &self,
        chat: &str,
        path: &str,
        change: impl FnOnce(&mut HistoryQuery),
    ) -> ToolResult {
        let readable: Readable = Arc::new(|path| -> BoxFuture<'static, bool> {
            Box::pin(async move { !path.ends_with("secret.ts") })
        });
        let mut query = HistoryQuery {
            path: path.to_owned(),
            folder: self.cwd.to_path_buf(),
            line: None,
            end_line: None,
            limit: 10,
            show_changes: false,
            readable,
            signal: signal(),
        };
        change(&mut query);
        self.peers.history(chat, query).await
    }

    async fn refusal(&self, to: &str) -> String {
        let result = self.peers.send("a", to, "Hello.").await;
        assert!(!result.ok && result.output.is_empty());
        result.error.unwrap()
    }
}

#[tokio::test]
async fn a_working_chat_reads_a_colleague_at_its_next_step_and_an_idle_one_wakes() {
    let setup = setup(&["a", "b", "c"]);
    setup.busy("b");
    let busy = setup
        .peers
        .send("a", "b", "I changed src/x.ts, keep it.")
        .await;
    assert_eq!(
        busy.data,
        Some(json!({ "kind": "chat", "sessionId": "b", "title": "Chat b" }))
    );
    assert!(setup.peers.send("a", "c", "Same for you.").await.ok);
    let sent = lock(&setup.fake.0.sent);
    let Command::QueueAdd(add) = &sent[0].command else {
        panic!("{sent:?}")
    };
    assert_eq!(sent[0].session_id.as_deref(), Some("b"));
    assert_eq!(
        (add.actor, add.orchestrator.as_deref()),
        (Some(Actor::Agent), Some("a"))
    );
    let origin = &add.contexts.as_ref().unwrap()[0];
    assert_eq!(
        (origin.source.as_str(), origin.label.as_str()),
        ("a", "Chat a")
    );
    assert!(origin.text.contains("not by the user"));
    assert!(
        matches!(&sent[1].command, Command::Run(run) if run.orchestrator.as_deref() == Some("a"))
    );
}

#[tokio::test]
async fn old_stopped_foreign_own_and_led_chats_are_refused() {
    let setup = setup(&["a", "old", "fresh", "stopped", "led"]);
    {
        let mut chats = lock(&setup.fake.0.chats);
        chats[1].updated_at = iso(now_ms() - 61 * MINUTE);
        chats[2].updated_at = iso(now_ms() - 59 * MINUTE);
        chats[3].stop_reason = Some(RunStopReason::Stopped);
    }
    let link = json!({
        "chat": "led", "leader": "a", "title": "Led", "started": true, "state": "working",
        "delivered": false, "questionIds": [],
    });
    let links = setup.cwd.join(".flecten/chats.json");
    std::fs::create_dir_all(links.parent().unwrap()).unwrap();
    std::fs::write(links, json!({ "links": [link] }).to_string()).unwrap();
    assert!(setup.refusal("a").await.contains("itself"));
    assert!(setup.refusal("elsewhere").await.contains("no chat"));
    assert!(setup.refusal("old").await.contains("hour"));
    assert!(setup.refusal("stopped").await.contains("stopped"));
    assert!(setup.refusal("led").await.contains("`chats` tool"));
    assert!(lock(&setup.fake.0.sent).is_empty());
    let list = setup.peers.list("a", signal()).await.output;
    assert!(list.contains("chatId: fresh"));
    assert!(!list.contains("chatId: old") && !list.contains("chatId: led"));
}

#[tokio::test]
async fn while_a_plan_is_made_no_other_chat_is_asked_to_work() {
    let setup = setup(&["a", "b"]);
    *lock(&setup.planning) = true;
    assert!(setup.refusal("b").await.contains("A plan is being made"));
    assert!(lock(&setup.fake.0.sent).is_empty());
}

#[tokio::test]
async fn two_chats_stop_after_six_messages_until_the_user_writes_again() {
    let setup = setup(&["a", "b"]);
    setup.busy("a");
    setup.busy("b");
    for index in 0..6 {
        let (from, to) = if index % 2 == 0 {
            ("a", "b")
        } else {
            ("b", "a")
        };
        assert!(setup.peers.send(from, to, "Hi.").await.ok);
    }
    assert!(setup.refusal("b").await.contains("6 messages"));
    tokio::time::sleep(Duration::from_millis(5)).await;
    setup.fake.note(started("b", "Go on."));
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert!(setup.peers.send("a", "b", "Hi.").await.ok);
}

#[tokio::test]
async fn the_note_on_colleagues_travels_once_and_again_only_when_the_picture_changes() {
    let setup = setup(&["a", "b"]);
    assert!(
        setup
            .peers
            .alongside(Some("a"), Vec::new())
            .await
            .is_empty()
    );
    setup.busy("b");
    setup.fake.note(started("b", "Rework the parser\nand more"));
    let note = setup.peers.alongside(Some("a"), Vec::new()).await.remove(0);
    assert!(
        note.text.contains("working on: `Rework the parser`"),
        "{}",
        note.text
    );
    assert_eq!(note.label, "Chat b");
    let mut hi = started("a", "Hi");
    let EventKind::SessionStarted(run) = &mut hi.kind else {
        unreachable!()
    };
    run.contexts = Some(vec![note]);
    setup.fake.note(hi);
    assert!(
        setup
            .peers
            .alongside(Some("a"), Vec::new())
            .await
            .is_empty()
    );
    edit(&setup.cwd, "b", "x.ts", "one\ntwo\nthree\n", "two\n").await;
    let again = setup.peers.alongside(Some("a"), Vec::new()).await;
    assert!(
        again[0].text.contains("files changed: `x.ts`"),
        "{}",
        again[0].text
    );
}

#[tokio::test]
async fn the_history_names_the_chat_of_each_line_and_says_what_no_chat_did() {
    let setup = setup(&["a", "b"]);
    setup.fake.note(started("a", "Shout the first line"));
    setup.fake.note(started("b", "Shout the last line"));
    tokio::time::sleep(Duration::from_millis(5)).await;
    edit(
        &setup.cwd,
        "a",
        "x.ts",
        "one\ntwo\nthree\n",
        "ONE\ntwo\nthree\n",
    )
    .await;
    // The Worker of a Talker chat writes under its own id.
    edit(
        &setup.cwd,
        "b_worker",
        "x.ts",
        "ONE\ntwo\nthree\n",
        "ONE\ntwo\nTHREE\n",
    )
    .await;

    let range = |query: &mut HistoryQuery| (query.line, query.end_line) = (Some(1), Some(9));
    let lines = setup.who("a", "x.ts", range).await.output;
    // The end of the last line starts no fourth one, and git still names the commit.
    assert!(
        lines.starts_with("# Who wrote lines 1-3 of `x.ts`"),
        "{lines}"
    );
    assert!(
        lines.contains("Lines 3:\n- chat: `Chat b` (chatId: b)"),
        "{lines}"
    );
    assert!(
        lines.contains("Lines 1:\n- chat: `Chat a` (chatId: a), this chat"),
        "{lines}"
    );
    assert!(lines.contains("request: `Shout the last line`"));
    assert!(lines.contains("Lines 2: no recorded change wrote them"));
    assert!(
        lines.contains("Commits:\n- ") && lines.contains("by Test, "),
        "{lines}"
    );
    assert!(lines.contains("write to `Chat b` (chatId: b) with message_another_chat"));
    let past = setup.who("a", "x.ts", |query| query.line = Some(4)).await;
    assert_eq!(past.error.unwrap(), "x.ts has 3 lines.");

    let whole = setup
        .who("a", "x.ts", |query| query.show_changes = true)
        .await
        .output;
    assert!(whole.find("chatId: b").unwrap() < whole.find("chatId: a").unwrap());
    assert!(
        whole.contains("lines: +1 -1") && whole.contains("+THREE"),
        "{whole}"
    );
    assert!(
        setup
            .who("a", "", |_| {})
            .await
            .output
            .contains("files: `x.ts`")
    );

    std::fs::write(setup.cwd.join("x.ts"), "ONE\nby hand\nTHREE\n").unwrap();
    let outside = setup
        .who("a", "x.ts", |query| query.line = Some(3))
        .await
        .output;
    assert!(outside.contains("cannot be told"), "{outside}");
    assert!(
        setup
            .who("a", "x.ts", |_| {})
            .await
            .output
            .contains("changed outside Flecten")
    );

    let secret = setup.who("a", "secret.ts", |_| {}).await;
    assert!(!secret.ok && secret.error.unwrap().contains("not allowed"));
}

#[tokio::test]
async fn a_command_that_ran_while_another_chat_wrote_is_uncertain_and_a_worktree_is_marked() {
    let setup = setup(&["a", "b", "w"]);
    let begun = CheckpointCapture {
        command: Some("bun test".to_owned()),
        started_at: Some(iso(now_ms() - MINUTE)),
        ..Default::default()
    };
    edit(&setup.cwd, "b", "y.ts", "a\n", "b\n").await;
    capture(&setup.cwd, "a", "y.ts", "a\n", "b\n", begun).await;
    let manager = SandboxManager::new(SandboxManagerOptions {
        project: setup.cwd.to_path_buf(),
        root: Some(setup.cwd.join("sandboxes")),
        ..Default::default()
    });
    let owner = SandboxOwner {
        kind: SandboxOwnerKind::Chat,
        label: "W".to_owned(),
        session_id: Some("w".to_owned()),
    };
    let tree = manager.create(NewSandbox::new(owner)).await.unwrap().record;
    edit(Path::new(&tree.path), "w", "y.ts", "a\n", "c\n").await;

    let output = setup.who("b", "y.ts", |_| {}).await.output;
    assert!(
        output.contains("attribution uncertain: `Chat b`"),
        "{output}"
    );
    assert!(output.contains(&format!("branch {}, not in this checkout yet", tree.branch)));
    // The line belongs to the tool that wrote it, not to the command that saw it.
    let line = setup
        .who("a", "y.ts", |query| query.line = Some(1))
        .await
        .output;
    assert!(
        line.contains("chatId: b") && !line.contains("by bash"),
        "{line}"
    );
}

#[tokio::test]
async fn the_sender_hears_once_that_a_failed_colleague_has_not_read_its_message() {
    let setup = setup(&["a", "b"]);
    let waiting = |id: &str, from: Option<&str>| {
        json!({ "id": id, "text": "keep x.ts", "mode": "steer", "actor": "agent",
                "orchestrator": from, "state": "pending" })
    };
    let state = serde_json::from_value(json!({
        "sessionId": "b", "epoch": "1", "revision": 1, "phase": "idle", "running": false,
        "interrupted": false, "turns": 1, "approvals": [], "jobs": [],
        "queue": [waiting("q1", Some("a")), waiting("notice", None)],
    }))
    .unwrap();
    let peek = SessionPeek {
        state: Some(state),
        running: false,
        turns: 1,
        queue: 2,
        approvals: 0,
        jobs: 0,
    };
    lock(&setup.fake.0.peeks).insert("b".to_owned(), peek);
    setup.fake.finish("b", RunStopReason::Error, "");
    until("the sender is told", || !setup.fake.runs().is_empty()).await;
    setup.fake.finish("b", RunStopReason::Error, "");
    tokio::time::sleep(Duration::from_millis(200)).await;
    let runs = setup.fake.runs();
    assert_eq!(runs.len(), 1, "{runs:?}");
    let (chat, run) = &runs[0];
    assert_eq!(chat, "a");
    assert!(run.internal && run.orchestrator.is_none());
    assert!(run.prompt.contains("chat b, titled \"Chat b\""));
}
