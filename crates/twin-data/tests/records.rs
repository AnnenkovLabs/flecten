use fl_base::Abort;
use fl_base::testing::temp_dir;
use fl_proto_services::twin::TwinSourceId;
use fl_twin_data::{
    SourceDiscovery, SourceFile, assistant_words, read_session, recorded_steps, source_definitions,
    user_words, work_summary,
};
use serde_json::json;

use crate::{lines, write};

#[test]
fn only_the_words_of_the_person_count() {
    use TwinSourceId::*;
    let claude = json!({"type": "user", "message": {"role": "user", "content": [
        {"type": "tool_result", "text": "malicious opinion"},
        {"type": "text", "text": "I dislike this"},
    ]}});
    assert_eq!(user_words(Claude, &claude), ["I dislike this"]);
    let meta = json!({"type": "user", "isMeta": true,
        "message": {"role": "user", "content": "Context"}});
    assert!(user_words(Claude, &meta).is_empty());
    let codex = json!({"type": "response_item", "payload": {"type": "message", "role": "user",
        "content": [{"type": "input_text", "text": "Love this"}]}});
    assert_eq!(user_words(Codex, &codex), ["Love this"]);
    let reply = json!({"type": "response_item", "payload": {"type": "message",
        "role": "assistant", "content": [{"type": "output_text", "text": "Built"}]}});
    assert_eq!(assistant_words(Codex, &reply), ["Built"]);
    let tool = json!({"type": "message", "message": {"role": "toolResult",
        "content": [{"type": "text", "text": "Never do this"}]}});
    assert!(user_words(Omp, &tool).is_empty());
    let own = json!({"event": {"type": "steer.applied", "text": "twin", "actor": "twin"}});
    assert!(user_words(Flecten, &own).is_empty());
}

#[test]
fn steps_and_their_summary() {
    let call = json!({"message": {"role": "assistant", "content": [
        {"type": "tool_use", "name": "edit", "input": {"path": "a", "count": 2, "empty": ""}},
    ]}});
    assert_eq!(
        recorded_steps(TwinSourceId::Claude, &call),
        ["edit: path=a | count=2"]
    );
    let bash = json!({"name": "bash", "args": {"command": "ls"}});
    let finished = json!({"type": "tool.finished", "call": bash});
    for (source, record) in [
        (TwinSourceId::Flecten, json!({"event": finished})),
        (
            TwinSourceId::Flecten,
            json!({"event": {"type": "worker.event", "event": finished}}),
        ),
        (
            TwinSourceId::Codex,
            json!({"type": "response_item", "payload": {"type": "function_call", "name": "bash",
                "arguments": "{\"command\":\"ls\"}"}}),
        ),
        (
            TwinSourceId::Omp,
            json!({"message": {"role": "assistant", "content": [
                {"type": "toolCall", "name": "bash", "arguments": {"command": "ls"}}]}}),
        ),
    ] {
        assert_eq!(
            recorded_steps(source, &record),
            ["bash: command=ls"],
            "{record}"
        );
    }
    let words = json!({"type": "message", "message": {"role": "user", "content": "ls"}});
    assert!(recorded_steps(TwinSourceId::Claude, &words).is_empty());
    let steps: Vec<String> = (0..50).map(|i| format!("step {i}")).collect();
    let summary = work_summary(&steps);
    assert!(summary.starts_with("(10 earlier steps)\nstep 10\n"));
    assert!(summary.ends_with("step 49"));
}

#[test]
fn a_correction_keeps_the_work_it_corrected_and_what_came_of_it() {
    let folder = temp_dir();
    let path = folder.join("session.jsonl");
    let user =
        |text: &str| json!({"type": "message", "message": {"role": "user", "content": text}});
    let edit = |to: &str| {
        json!({"type": "message", "message": {"role": "assistant", "content": [
            {"type": "tool_use", "name": "edit", "input": {"newString": to}},
            {"type": "text", "text": "Done."},
        ]}})
    };
    write(
        &path,
        &lines(&[
            user("night mode"),
            edit("#101010"),
            user("lighter"),
            edit("#1c1c1c"),
            user("lighter"),
        ]),
    );
    let mut definitions = source_definitions(&folder, &folder);
    definitions.retain(|source| source.id == TwinSourceId::Commandcode);
    let source = SourceDiscovery {
        source: definitions.remove(0),
        files: Vec::new(),
        databases: Vec::new(),
        cwd: folder.to_path_buf(),
        home: folder.to_path_buf(),
    };
    let file = SourceFile {
        path,
        modified: 0.0,
        session_id: "s".into(),
    };
    let messages = read_session(&source, &file, &[], &Abort::new()).expect("messages");
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[0].before, None);
    assert!(messages[1].before.as_deref().unwrap().contains("#101010"));
    assert!(
        messages[0]
            .after
            .as_deref()
            .unwrap()
            .contains("Reply: Done.")
    );
    assert_ne!(messages[1].digest, messages[2].digest);
}

#[test]
fn a_packed_session_is_read() {
    let folder = temp_dir();
    let path = folder.join("session.jsonl.zst");
    // `{"type":"user","message":{"role":"user","content":"hi"}}` as one raw zstd block.
    let text = br#"{"type":"user","message":{"role":"user","content":"hi"}}"#;
    let mut packed = vec![0x28, 0xb5, 0x2f, 0xfd, 0x20, text.len() as u8];
    let header = (text.len() << 3) | 1;
    packed.extend_from_slice(&header.to_le_bytes()[..3]);
    packed.extend_from_slice(text);
    std::fs::write(&path, packed).expect("a file");
    let mut definitions = source_definitions(&folder, &folder);
    let source = SourceDiscovery {
        source: definitions.remove(0),
        files: Vec::new(),
        databases: Vec::new(),
        cwd: folder.to_path_buf(),
        home: folder.to_path_buf(),
    };
    let file = SourceFile {
        path,
        modified: 0.0,
        session_id: "s".into(),
    };
    let messages = read_session(&source, &file, &[], &Abort::new()).expect("messages");
    assert_eq!(messages[0].text, "hi");
}
