//! What a page says when no model writes it, and what the notes of a summary may cost it.

use std::sync::{Arc, Mutex};

use fl_base::Abort;
use fl_context::{PROFILE_4, SummarizeContext};
use fl_events::event::CompactionSource;
use fl_events::{EventKind, Message};
use fl_memory::{PageWriter, PageWriterOptions, summary_output_tokens};
use fl_ports::MemoryRuntime as _;
use fl_ports::testing::{ScriptedProvider, Turn, text_turn};
use fl_proto::reasoning_effort::ReasoningEffort;
use serde_json::{Value, json};

use crate::support::{Port, calls, human, result, runtime};

const WORDS: &str = "Always use concise answers";

struct Written {
    markdown: String,
    source: CompactionSource,
    saved: usize,
    /// What the next turn is told about notes that were not saved.
    refused: bool,
    events: Vec<EventKind>,
}

async fn write(turn: Turn, messages: &[Message]) -> Written {
    let port = Arc::new(Port::default());
    let memory = runtime(port.clone(), messages.to_vec());
    let events = Arc::<Mutex<Vec<EventKind>>>::default();
    let seen = events.clone();
    let options = PageWriterOptions {
        provider: ScriptedProvider::new(vec![turn]),
        max_output_tokens: 2000,
        context_window: 50_000,
        reasoning: None,
        sink: None,
        memory_checkpoint: Some(memory.clone()),
        on_event: Some(Arc::new(move |event| seen.lock().unwrap().push(event))),
    };
    let writer = PageWriter::new(options, 0);
    let context = SummarizeContext {
        profile: PROFILE_4,
        target_tokens: 4000,
        signal: Abort::new(),
        archive_messages: messages,
        loaded_tools: None,
        active_page: None,
    };
    writer.write(messages, context, None, None).await.unwrap();
    let page = writer.last().unwrap();
    let saved = port.records.lock().unwrap().len();
    let notice = memory.refresh(1200).await;
    let refused = notice.is_some_and(|notice| notice.text.contains("Memory checkpoint failed"));
    let events = events.lock().unwrap().clone();
    Written {
        markdown: page.markdown,
        source: page.source,
        saved,
        refused,
        events,
    }
}

async fn alone(messages: &[Message]) -> String {
    let page = write(text_turn("no summary"), messages).await;
    assert_eq!(page.source, CompactionSource::Deterministic);
    page.markdown
}

fn report(op: &str, summary: &str, evidence: &str, next: &str) -> Value {
    json!({ "op": op, "summary": summary, "evidence": [evidence], "next": next })
}

#[tokio::test]
async fn a_page_tells_what_the_agent_reported_about_it() {
    let next = "Build only the dashboard shell";
    let done = report(
        "complete",
        "Login and Registration verified",
        "Checks passed",
        next,
    );
    let page = alone(&[
        human("Build authentication and a dashboard"),
        calls(&[("c", "context", done)]),
        result("c", "context", "Page completed"),
    ])
    .await;
    for part in [
        "Login and Registration verified",
        "Checks passed",
        "## Next step",
        next,
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }

    let next = "Provide auth.json before resuming verification";
    let blocked = report(
        "block",
        "Required fixture is missing",
        "read returned ENOENT",
        next,
    );
    let page = alone(&[
        human("Verify authentication"),
        calls(&[("b", "context", blocked)]),
        result("b", "context", "Page blocked"),
    ])
    .await;
    let progress = page.split("## Where").next().unwrap();
    assert!(!progress.contains("Required fixture is missing"), "{page}");
    assert!(
        page.contains("Unfinished logical page: Required fixture is missing"),
        "{page}"
    );
    assert!(page.contains("read returned ENOENT"));
    assert!(page.contains(&format!("## Next step\n- {next}")), "{page}");
}

#[tokio::test]
async fn only_a_result_of_the_same_call_proves_a_change() {
    let mut failed = result("failed", "edit", "File changed since the last read");
    if let Message::Tool(turn) = &mut failed {
        turn.is_error = Some(true);
    }
    let mut claim = calls(&[
        ("failed", "edit", json!({"path": "src/failed.ts"})),
        ("missing", "edit", json!({"path": "src/missing.ts"})),
        ("edited", "edit", json!({"path": "src/fixed.ts"})),
        ("checked", "bash", json!({"command": "bun test"})),
        ("other", "edit", json!({"path": "src/wrong.ts"})),
    ]);
    if let Message::Assistant(turn) = &mut claim {
        turn.content = "Both files are fixed and all checks passed".to_owned();
    }
    let page = alone(&[
        human("Fix both files and run the checks"),
        claim,
        result("checked", "bash", "12 pass, exit code 0"),
        failed,
        result("edited", "edit", "Replaced one occurrence"),
        result("other", "read", "contents"),
        result("orphan", "edit", "success"),
    ])
    .await;
    let progress = page.split("## Where").next().unwrap();
    for part in [
        "edit src/fixed.ts returned successfully: Replaced one occurrence",
        "bash `bun test` returned successfully: 12 pass, exit code 0",
    ] {
        assert!(progress.contains(part), "{part}: {page}");
    }
    for part in ["src/failed.ts", "src/missing.ts", "src/wrong.ts"] {
        assert!(!progress.contains(part), "{part}: {page}");
    }
    for part in [
        "edit src/failed.ts failed; effects unverified",
        "edit src/missing.ts result unavailable; execution and effects unverified",
        "edit src/wrong.ts result unavailable",
        "read result has no matching call",
        "edit result has no matching call",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    assert!(!page.contains("Both files are fixed"));
}

#[tokio::test]
async fn the_latest_words_of_the_person_are_the_next_step() {
    let says = |text: &str| {
        let mut turn = calls(&[]);
        if let Message::Assistant(answer) = &mut turn {
            text.clone_into(&mut answer.content);
        }
        turn
    };
    let latest = "Keep the public name.\nOnly fix the empty input case.";
    let page = alone(&[
        human("Rename the old helper"),
        says("I will rename every caller"),
        human(latest),
        says("Next I will rename every caller"),
    ])
    .await;
    let next = page.split("## Next step\n").nth(1).unwrap();
    let next = next.split("## Open risks").next().unwrap();
    assert!(
        next.contains(latest) && !next.contains("rename every caller"),
        "{page}"
    );
    assert!(
        page.contains("## Original request (verbatim)\nRename the old helper"),
        "{page}"
    );
}

#[tokio::test]
async fn bad_notes_do_not_cost_the_summary_and_a_bad_summary_saves_no_notes() {
    let note = json!({
        "key": "style/a", "kind": "preference", "summary": "s", "content": "Be brief.",
        "reason": "r", "priority": "normal", "expectedRevision": 0,
        "evidence": [{"role": "user", "quote": WORDS}],
    });
    let mut invented = note.clone();
    invented["evidence"][0]["quote"] = "never said at all".into();
    for (progress, notes, saved, refused) in [
        ("kept the API", json!([note]), 1, false),
        ("kept the API", json!([]), 0, false),
        ("kept the API", json!([{"text": "missing source"}]), 0, true),
        ("kept the API", json!([note, note, note, note]), 0, true),
        ("kept the API", json!([invented]), 0, true),
        ("", json!([note]), 0, false),
    ] {
        let answer = json!({
            "progress": progress, "locations": "l", "instructions": "i", "nextSteps": "n",
            "risks": "r", "memoryCandidates": notes,
        });
        let page = write(text_turn(&answer.to_string()), &[human(WORDS)]).await;
        let by_model = page.source == CompactionSource::Model;
        let seen = (by_model, page.saved, page.refused);
        assert_eq!(seen, (!progress.is_empty(), saved, refused), "{notes}");
        assert!(!page.markdown.contains("memoryCandidates"));
        assert_eq!(
            page.events
                .iter()
                .any(|e| e.name() == "context.summary.failed"),
            !by_model
        );
    }
}

#[test]
fn a_model_that_thinks_gets_room_for_it_in_a_summary() {
    use ReasoningEffort::{High, Max, None as Off};
    for (output, effort, window, tokens) in [
        (32_768, None, None, 4_000),
        (32_768, Some(Off), None, 4_000),
        (32_768, Some(High), Some(100_000), 20_384),
        (16_384, Some(High), Some(100_000), 16_384),
        (64_000, Some(Max), Some(12_000), 12_000),
    ] {
        assert_eq!(summary_output_tokens(output, effort, window), tokens);
    }
}
