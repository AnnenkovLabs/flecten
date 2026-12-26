use fl_base::testing::temp_dir;
use fl_events::event::EventKind;
use fl_events::storage::{EventEnvelope, SessionListOptions};
use fl_store::events::{
    ORIGINAL_BRANCH, ReplayEvent, ReplayResult, list_sessions, project_branches, read_session,
    read_tolerant, record_session_event, replay_messages,
};
use serde_json::{Value, json};

use crate::support::{answer, event, seed, started, turn};

fn replay(events: &[(u64, Value)]) -> ReplayResult {
    let events = events.iter().map(|(seq, value)| ReplayEvent {
        seq: *seq,
        event: event(value.clone()),
    });
    replay_messages(events.collect())
}

fn numbered(events: Vec<Value>) -> Vec<(u64, Value)> {
    (1..).zip(events).collect()
}

fn messages(result: &ReplayResult) -> Value {
    serde_json::to_value(&result.messages).unwrap()
}

fn call(id: &str, name: &str) -> Value {
    json!({ "id": id, "name": name, "args": {} })
}

fn calls(id: &str, calls: Value) -> Value {
    json!({ "type": "message.finished", "sessionId": id, "text": "", "reasoning": "", "toolCalls": calls })
}

fn result(call: Value, result: Value) -> Value {
    json!({ "type": "tool.finished", "sessionId": "s", "call": call, "result": result })
}

#[test]
fn a_tool_conversation_comes_back_in_the_order_of_the_calls() {
    let (first, second) = (call("a", "read"), call("b", "grep"));
    let usage = |input: u64| json!({ "type": "usage", "sessionId": "s", "usage": { "input": input, "output": 2, "cached": 1 } });
    let replayed = replay(&numbered(vec![
        started("s", "do both"),
        turn("s", "started", 1),
        calls("s", json!([first, second])),
        usage(10),
        result(
            second.clone(),
            json!({ "ok": false, "output": "b detail", "error": "boom" }),
        ),
        result(first.clone(), json!({ "ok": true, "output": "a output" })),
        usage(5),
        turn("s", "finished", 1),
        answer("s", "done"),
        crate::support::finished("s", "end"),
    ]));
    assert!(replayed.gaps.is_empty() && replayed.duplicate_seqs.is_empty());
    assert_eq!(
        (
            replayed.usage.input,
            replayed.usage.output,
            replayed.usage.cached
        ),
        (15, 4, 2)
    );
    assert_eq!(
        messages(&replayed),
        json!([
            { "role": "user", "content": "do both", "memorySource": "do both" },
            { "role": "assistant", "content": "", "reasoning": "", "toolCalls": [first, second] },
            { "role": "tool", "toolCallId": "a", "name": "read", "content": "a output" },
            { "role": "tool", "toolCallId": "b", "name": "grep", "content": "Error: boom\n\nb detail", "isError": true },
            { "role": "assistant", "content": "done", "reasoning": "", "toolCalls": [] },
        ])
    );
}

#[test]
fn an_interrupted_batch_gets_a_result_for_every_call() {
    let replayed = replay(&numbered(vec![
        started("s", "go"),
        calls("s", json!([call("r", "read"), call("w", "write")])),
        result(
            call("r", "read"),
            json!({ "ok": true, "output": "read output" }),
        ),
        json!({ "type": "run.interrupted", "sessionId": "s", "at": 1, "reason": "crash" }),
        started("s", "/continue"),
    ]));
    let shown = messages(&replayed);
    let roles: Vec<&str> = shown
        .as_array()
        .unwrap()
        .iter()
        .map(|one| one["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, ["user", "assistant", "tool", "tool", "user"]);
    assert_eq!(shown[2]["content"], "read output");
    assert_eq!(shown[3]["isError"], true);
    assert!(
        shown[3]["content"]
            .as_str()
            .unwrap()
            .contains("Whether the operation completed is unknown")
    );
}

#[test]
fn repeated_and_missing_numbers_are_reported() {
    let replayed = replay(&[
        (1, started("s", "hello")),
        (2, answer("s", "first")),
        (2, answer("s", "duplicate")),
        (4, answer("s", "second")),
    ]);
    assert_eq!(replayed.duplicate_seqs, [2]);
    assert_eq!(
        (replayed.gaps[0].after_seq, replayed.gaps[0].before_seq),
        (2, 4)
    );
    assert_eq!(replayed.messages.len(), 3);
}

#[test]
fn a_summary_stays_in_the_history_once() {
    let with = |text: &str, summary: &str| {
        let mut message = answer("s", text);
        message["summary"] = summary.into();
        messages(&replay(&numbered(vec![started("s", "hi"), message])))[1]["content"].clone()
    };
    assert_eq!(
        with("answer", "<p>x</p>"),
        "answer\n\n<summary><p>x</p></summary>"
    );
    assert_eq!(with(" same ", "same"), "<summary>same</summary>");
    assert_eq!(with("", "only"), "<summary>only</summary>");
}

#[test]
fn a_compaction_replaces_old_turns_and_results_without_calls() {
    let mut command = started("s", "/fix");
    command["input"] = "Fix the bug".into();
    let events = vec![
        command,
        calls("s", json!([call("c", "read")])),
        result(call("c", "read"), json!({ "ok": true, "output": "file" })),
        answer("s", "Found it"),
    ];
    assert_eq!(
        messages(&replay(&numbered(events.clone())))[0]["content"],
        "Fix the bug"
    );
    let compacted = |kept: Value| {
        let mut compaction = json!({ "type": "context.compacted", "sessionId": "s", "summary": "page 1", "pruned": 0 });
        if !kept.is_null() {
            compaction["kept"] = kept;
        }
        let events = [events.clone(), vec![compaction]].concat();
        messages(&replay(&numbered(events)))
    };
    let two = compacted(json!(2));
    assert_eq!(
        (&two[0]["content"], &two[1]["content"]),
        (&json!("page 1"), &json!("Found it"))
    );
    assert_eq!(two.as_array().unwrap().len(), 2);
    assert_eq!(compacted(json!(0)).as_array().unwrap().len(), 1);
    assert_eq!(compacted(Value::Null).as_array().unwrap().len(), 4);
}

#[test]
fn a_dead_end_that_was_left_stays_left_in_a_reopened_chat() {
    let mut begin = call("b", "context");
    begin["args"] = json!({ "op": "begin", "title": "Auth", "objective": "Fix auth" });
    let events = vec![
        started("s", "Fix auth"),
        calls("s", json!([begin.clone()])),
        result(begin, json!({ "ok": true, "output": "Page opened" })),
        calls("s", json!([call("r", "read")])),
        result(
            call("r", "read"),
            json!({ "ok": true, "output": "wrong.ts" }),
        ),
        json!({
            "type": "context.rewound", "sessionId": "s", "summary": "Dead end in wrong.ts",
            "next": "Inspect auth.ts", "focus": "token refresh",
        }),
        answer("s", "Fixed auth.ts"),
    ];
    let left = messages(&replay(&numbered(events)));
    let text = left.to_string();
    assert!(
        !text.contains("\"toolCallId\":\"r\"") && text.contains("Fix auth"),
        "{text}"
    );
    let mut turns = left.as_array().unwrap().iter();
    let note = turns.find(|turn| {
        turn["content"]
            .as_str()
            .unwrap()
            .contains("[Context Rewound]")
    });
    let note = note.expect("a note about the dead end");
    let said = note["content"].as_str().unwrap();
    assert!(
        said.contains("[Context Rewound]\nSummary: Dead end in wrong.ts"),
        "{said}"
    );
    assert!(
        said.contains("Inspect auth.ts") && said.contains("Focus: token refresh"),
        "{said}"
    );
    assert_eq!(note["synthetic"], true);
    assert_eq!(
        left.as_array().unwrap().last().unwrap()["content"],
        "Fixed auth.ts"
    );
    let kept: Vec<fl_events::Message> = serde_json::from_value(left.clone()).unwrap();
    assert_eq!(
        fl_context::page_state(&kept, &|_| false)
            .active
            .unwrap()
            .title,
        "Auth"
    );
}

fn edited(branch: &str, parent: &str, message: &str, target: u64) -> Value {
    json!({ "type": "history.edited", "sessionId": "s", "branchId": branch, "parentBranchId": parent, "messageId": message, "targetSequence": target })
}

fn selected(branch: &str) -> Value {
    json!({ "type": "history.selected", "sessionId": "s", "branchId": branch })
}

fn texts(events: Vec<fl_ports::TimedEvent>) -> Vec<String> {
    let text = |timed: fl_ports::TimedEvent| match timed.event.kind {
        EventKind::SessionStarted(started) => started.prompt,
        EventKind::MessageFinished(message) => message.text,
        _ => String::new(),
    };
    events.into_iter().map(text).collect()
}

#[tokio::test]
async fn an_edited_message_makes_a_branch_that_can_be_left_and_entered_again() {
    let dir = temp_dir();
    let mut events = vec![
        started("s", "one"),
        answer("s", "1"),
        started("s", "two"),
        answer("s", "2"),
        edited("b", ORIGINAL_BRANCH, "m_3", 3),
        started("s", "two again"),
        answer("s", "2b"),
    ];
    seed(&dir, "s", &events);
    let journal = fl_base::paths::session_paths(&dir, "s").unwrap().events;
    assert_eq!(
        texts(read_session(&dir, "s").await.unwrap()),
        ["one", "1", "two again", "2b"]
    );
    let read = read_tolerant(&journal).await.unwrap().envelopes;
    let branch = project_branches(&read).unwrap();
    assert_eq!(branch.branch_id, "b");
    let versions = serde_json::to_value(&branch.message_versions).unwrap();
    assert_eq!(
        versions[1],
        json!({ "messageId": "m_3", "current": 2, "variants": ["m_3", "b"] })
    );
    assert_eq!(branch.destinations["m_3"], ORIGINAL_BRANCH);
    assert_eq!(branch.destinations["b"], "b");
    assert!(branch.pending.is_none());

    // The list tells about the selected branch.
    let listed = list_sessions(&dir, SessionListOptions::default())
        .await
        .unwrap();
    assert_eq!(
        (listed[0].last_prompt.as_str(), listed[0].message_count),
        ("two again", 2)
    );
    events.push(selected(ORIGINAL_BRANCH));
    events.push(answer("s", "2 more"));
    seed(&dir, "s", &events);
    record_session_event(&dir, &event(selected(ORIGINAL_BRANCH)))
        .await
        .unwrap();
    assert_eq!(
        texts(read_session(&dir, "s").await.unwrap()),
        ["one", "1", "two", "2", "2 more"]
    );
    let listed = list_sessions(&dir, SessionListOptions::default())
        .await
        .unwrap();
    assert_eq!(
        (listed[0].last_prompt.as_str(), listed[0].message_count),
        ("two", 3)
    );
}

#[tokio::test]
async fn an_edit_without_its_message_is_pending_and_a_wrong_one_is_refused() {
    let dir = temp_dir();
    let journal = fl_base::paths::session_paths(&dir, "s").unwrap().events;
    let project = async |events: &[Value]| {
        seed(&dir, "s", events);
        project_branches(&read_tolerant(&journal).await.unwrap().envelopes)
    };
    let start = started("s", "one");
    let branch = project(&[start.clone(), edited("b", ORIGINAL_BRANCH, "m_1", 1)])
        .await
        .unwrap();
    let pending = branch.pending.unwrap();
    assert_eq!(
        (
            pending.variant_id.as_str(),
            pending.parent_branch_id.as_str()
        ),
        ("b", ORIGINAL_BRANCH)
    );
    assert!(branch.selected.is_empty());
    for (wrong, message) in [
        (
            edited("b", "none", "m_1", 1),
            "Invalid conversation branch boundary",
        ),
        (
            edited("b", ORIGINAL_BRANCH, "m_1", 7),
            "Invalid conversation branch boundary",
        ),
        (
            edited(ORIGINAL_BRANCH, ORIGINAL_BRANCH, "m_1", 1),
            "Invalid conversation branch boundary",
        ),
        (
            edited("b", ORIGINAL_BRANCH, "m_2", 1),
            "Invalid edited message identity",
        ),
        (selected("none"), "Unknown conversation branch"),
    ] {
        let error = project(&[start.clone(), wrong]).await.unwrap_err();
        assert_eq!(error.message, message);
    }
}

#[tokio::test]
async fn a_silent_continuation_is_no_message_of_the_person() {
    let dir = temp_dir();
    let mut silent = started("s", "/continue");
    silent["continuation"] = true.into();
    let events = [
        started("s", "Build the sidebar"),
        answer("s", "First"),
        silent,
        answer("s", "Second"),
    ];
    let shown = messages(&replay(&numbered(events.to_vec())));
    assert_eq!(shown[0]["memorySource"], "Build the sidebar");
    assert_eq!(
        shown[2],
        json!({ "role": "user", "content": "/continue", "synthetic": true })
    );

    seed(&dir, "s", &events);
    let journal = fl_base::paths::session_paths(&dir, "s").unwrap().events;
    let branch = project_branches(&read_tolerant(&journal).await.unwrap().envelopes).unwrap();
    assert_eq!(
        (branch.visible_messages.len(), branch.message_versions.len()),
        (1, 1)
    );
    let listed = list_sessions(&dir, SessionListOptions::default())
        .await
        .unwrap();
    assert_eq!(
        (listed[0].title.as_str(), listed[0].last_prompt.as_str()),
        ("Build the sidebar", "Build the sidebar")
    );
    // The list that is kept while the chat runs says the same.
    for event_value in &events {
        record_session_event(&dir, &event(event_value.clone()))
            .await
            .unwrap();
    }
    let listed = list_sessions(&dir, SessionListOptions::default())
        .await
        .unwrap();
    assert_eq!(
        (listed[0].title.as_str(), listed[0].last_prompt.as_str()),
        ("Build the sidebar", "Build the sidebar")
    );
}

#[test]
fn a_branch_has_the_summary_only_when_it_starts_after_it() {
    let mut events = vec![
        started("s", "first"),
        answer("s", "1"),
        started("s", "second"),
        answer("s", "2"),
        json!({ "type": "context.compacted", "sessionId": "s", "summary": "page 1", "pruned": 0, "kept": 0 }),
        started("s", "after the summary"),
        answer("s", "3"),
    ];
    let told = |events: &[Value]| {
        let lines = (1..)
            .zip(events)
            .map(|(seq, event)| crate::support::envelope(seq, event));
        let read: Vec<EventEnvelope> = lines
            .map(|line| serde_json::from_value(line).unwrap())
            .collect();
        let branch = project_branches(&read).unwrap();
        let events = branch.selected.iter().map(|&at| ReplayEvent {
            seq: read[at].seq,
            event: read[at].event.clone(),
        });
        let shown = messages(&replay_messages(events.collect()));
        let texts = shown
            .as_array()
            .unwrap()
            .iter()
            .map(|one| one["content"].as_str().unwrap().to_owned());
        texts.collect::<Vec<_>>()
    };
    let whole = ["page 1", "after the summary", "3"];
    assert_eq!(told(&events), whole);
    events.extend([
        edited("late", ORIGINAL_BRANCH, "m_6", 6),
        started("s", "late edit"),
    ]);
    assert_eq!(told(&events), ["page 1", "late edit"]);
    events.extend([
        edited("early", "late", "m_3", 3),
        started("s", "early edit"),
    ]);
    let early = ["first", "1", "early edit"];
    assert_eq!(told(&events), early);
    for _ in 0..2 {
        events.push(selected(ORIGINAL_BRANCH));
        assert_eq!(told(&events), whole);
        events.push(selected("early"));
        assert_eq!(told(&events), early);
    }
}
