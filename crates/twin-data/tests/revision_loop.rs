use fl_proto_services::twin::TwinPhase;
use fl_twin_data::{RevisionCheck, TwinRevisionLoopGuard};

fn revision<'a>(phase: TwinPhase, instructions: &'a str, result: &'a str) -> RevisionCheck<'a> {
    RevisionCheck {
        phase,
        voice: "Not this.",
        instructions,
        result: Some(result),
        last_step: Some("edit(a.ts): ok"),
    }
}

#[test]
fn the_same_request_or_unchanged_work_ends_the_revisions() {
    let mut guard = TwinRevisionLoopGuard::default();
    assert_eq!(
        guard.observe(&revision(TwinPhase::Final, "Fix issue A", "Broken")),
        None
    );
    let stalled = guard.observe(&revision(TwinPhase::Final, "Now try B", "broken!"));
    assert!(stalled.unwrap().starts_with("Agent output did not change"));
    let repeated = guard.observe(&revision(TwinPhase::Final, "fix issue: a.", "Better"));
    assert!(
        repeated
            .unwrap()
            .starts_with("Twin repeated the same revision request.")
    );
    // Another phase is another conversation, and a new message starts over.
    assert_eq!(
        guard.observe(&revision(TwinPhase::Checkpoint, "Fix issue A", "Broken")),
        None
    );
    guard.reset();
    assert_eq!(
        guard.observe(&revision(TwinPhase::Final, "Fix issue A", "Broken")),
        None
    );
}

#[test]
fn a_text_that_repeats_itself_is_never_sent() {
    let text = "again and again ".repeat(80);
    let mut guard = TwinRevisionLoopGuard::default();
    let found = guard.observe(&revision(TwinPhase::Checkpoint, &text, ""));
    assert!(
        found
            .unwrap()
            .starts_with("Stopped output repetition doom loop")
    );
}
