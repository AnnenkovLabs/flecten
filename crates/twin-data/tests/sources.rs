use std::path::Path;

use fl_base::Abort;
use fl_base::testing::temp_dir;
use fl_proto_services::twin::{TwinSourceId, TwinSourceStatus};
use fl_twin_data::{
    collect_training_messages, discover_source, parse_taste_markdown, source_definitions,
};
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::{lines, write};

fn database(path: &Path, sql: &str) {
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("folders");
    let db = Connection::open(path).expect("a database");
    db.execute_batch(sql).expect("tables");
}

#[tokio::test]
async fn the_work_of_subagents_is_left_out() {
    let home = temp_dir();
    let said = |text: &str| json!({"type": "user", "message": {"role": "user", "content": text}});
    let claude = home.join(".claude/projects/demo");
    let mirror = json!({"type": "user", "sourceToolAssistantUUID": "tool-1",
        "message": {"role": "user", "content": "Tool output mirror"}});
    write(
        &claude.join("main.jsonl"),
        &lines(&[said("Direct prompt"), mirror]),
    );
    write(
        &claude.join("side.jsonl"),
        &json!({"type": "user", "isSidechain": true,
            "message": {"role": "user", "content": "Sidechain"}})
        .to_string(),
    );
    write(
        &claude.join("subagents/child.jsonl"),
        &said("Child").to_string(),
    );
    let part = |text: &str, kind: &str| {
        json!({"type": "response_item", "payload": {"type": "message", "role": "user",
            "content": [{"type": "input_text", "text": text}],
            "internal_chat_message_metadata_passthrough": {
                "content_item_kinds": [format!("{kind}.text")],
                "content_item_metadata": [{"provenance": {"type": kind}}]}}})
    };
    let codex = home.join(".codex/sessions/2026");
    write(
        &codex.join("root.jsonl"),
        &lines(&[
            json!({"type": "session_meta", "payload": {"source": "vscode", "thread_source": "user"}}),
            part("# AGENTS.md instructions", "agents_md"),
            part("Codex reaction", "user"),
        ]),
    );
    write(
        &codex.join("subagent.jsonl"),
        &lines(&[
            json!({"type": "session_meta", "payload": {"thread_source": "subagent",
                "source": {"subagent": {"thread_spawn": {"parent_thread_id": "r", "depth": 1}}},
                "parent_thread_id": "r"}}),
            part("Codex subagent task", "user"),
        ]),
    );
    let omp = home.join(".omp/agent/sessions/workspace");
    let session = |head: Value, text: &str| {
        lines(&[
            head,
            json!({"type": "message", "message": {"role": "user", "content": text}}),
        ])
    };
    write(
        &omp.join("root.jsonl"),
        &session(json!({"type": "session", "id": "o"}), "OMP prompt"),
    );
    write(
        &omp.join("sub.jsonl"),
        &session(
            json!({"type": "session", "id": "c", "parentSession": "o"}),
            "OMP child",
        ),
    );
    write(
        &omp.join("parent/nested.jsonl"),
        &session(json!({"type": "session", "id": "n"}), "OMP nested"),
    );
    write(
        &home.join(".flecten/sessions/s1/events.jsonl"),
        &lines(&[
            json!({"event": {"type": "session.started", "prompt": "Own prompt"}}),
            json!({"event": {"type": "session.started", "prompt": "Twin", "actor": "twin"}}),
            json!({"event": {"type": "steer.applied", "text": "Twin steer", "actor": "twin"}}),
            json!({"event": {"type": "steer.applied", "text": "Own steer"}}),
        ]),
    );
    write(
        &home.join(".flecten/sessions/s1_worker/events.jsonl"),
        &json!({"event": {"type": "session.started", "prompt": "Worker"}}).to_string(),
    );
    database(
        &home.join(".local/share/opencode/opencode.db"),
        r#"CREATE TABLE session(id TEXT, parent_id TEXT, data TEXT);
        CREATE TABLE message(id TEXT, session_id TEXT, data TEXT);
        CREATE TABLE part(id TEXT, message_id TEXT, data TEXT);
        INSERT INTO session VALUES ('s', NULL, '{}'), ('sub', 's', '{}');
        INSERT INTO message VALUES ('u', 's', '{"role":"user"}'), ('x', 'sub', '{"role":"user"}');
        INSERT INTO part VALUES ('p1', 'u', '{"type":"text","text":"Make it inline"}'),
          ('p2', 'u', '{"type":"text","text":"Injected","synthetic":true}'),
          ('p3', 'x', '{"type":"text","text":"Subagent task"}');"#,
    );
    database(
        &home.join(".hermes/state.db"),
        "CREATE TABLE sessions(id TEXT, source TEXT, created_source TEXT, parent_session_id TEXT);
        CREATE TABLE messages(id INTEGER, session_id TEXT, role TEXT, content TEXT, display_kind TEXT);
        INSERT INTO sessions VALUES ('r', 'local', 'desktop', NULL), ('c', 'subagent', 'subagent', 'r');
        INSERT INTO messages VALUES (1, 'r', 'user', 'Hermes prompt', NULL),
          (2, 'r', 'user', 'Delegation', 'async'), (3, 'c', 'user', 'Task', NULL);",
    );
    database(
        &home.join(".local/share/kilo/kilo.db"),
        r#"CREATE TABLE session_v2(id TEXT, parent_id TEXT);
        CREATE TABLE session_message(id TEXT, session_id TEXT, type TEXT, data TEXT);
        INSERT INTO session_v2 VALUES ('root', NULL), ('child', 'root');
        INSERT INTO session_message VALUES ('m1', 'root', 'user', '{"text":"OpenCode v2 prompt"}'),
          ('m2', 'child', 'user', '{"text":"OpenCode v2 subagent"}');"#,
    );
    std::fs::create_dir_all(home.join(".cursor/chats")).expect("folders");

    let mut found = Vec::new();
    for source in source_definitions(&home, &home) {
        let at = discover_source(source, home.to_path_buf(), home.to_path_buf(), Abort::new());
        found.push(at.await.expect("a discovery"));
    }
    let of = |id| found.iter().find(|f| f.source.id == id).expect("a source");
    for id in [
        TwinSourceId::Claude,
        TwinSourceId::Codex,
        TwinSourceId::Omp,
        TwinSourceId::Flecten,
        TwinSourceId::Opencode,
        TwinSourceId::Hermes,
        TwinSourceId::Kilo,
    ] {
        assert_eq!(of(id).source.sessions, 1, "{id:?}");
    }
    assert_eq!(
        of(TwinSourceId::Cursor).source.status,
        TwinSourceStatus::Unsupported
    );
    assert_eq!(
        of(TwinSourceId::Commandcode).source.status,
        TwinSourceStatus::Missing
    );

    let all = collect_training_messages(
        found,
        Vec::new(),
        Vec::new(),
        Abort::new(),
        Box::new(|_| {}),
    );
    let all = all.await.expect("messages");
    let mut texts: Vec<&str> = all.messages.iter().map(|m| m.text.as_str()).collect();
    texts.sort_unstable();
    assert_eq!(
        texts,
        [
            "Codex reaction",
            "Direct prompt",
            "Hermes prompt",
            "Make it inline",
            "OMP prompt",
            "OpenCode v2 prompt",
            "Own prompt",
            "Own steer"
        ]
    );
    assert_eq!(all.sessions.len(), 7);
}

#[test]
fn taste_entries_keep_their_category() {
    let content =
        "# Tooling\n## Git\n- Commit often\n  and small\n\n- See [a/taste.md](a/taste.md)\n";
    let found = parse_taste_markdown(content, "/t/taste.md", "global", &[]);
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].text,
        "[Taste: global / Tooling / Git]\nCommit often\nand small"
    );
    assert_eq!(found[0].reference, "/t/taste.md:3");
}
