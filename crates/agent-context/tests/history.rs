use fl_agent_context::{CALL_CANCELLED, ToolCalls, compact_context_if_needed};
use fl_base::testing::temp_dir;
use fl_base::{Abort, Error, codes};

use crate::support::{answer, bench, long_page, person, prose};

#[tokio::test]
async fn a_changed_system_prompt_inside_a_page_is_refused() {
    let folder = temp_dir();
    let messages = vec![person("One."), answer("Done.", &[]), person("Two.")];
    let mut chat = bench(&folder, 100_000, messages);
    let first = compact_context_if_needed(&chat.history, &chat.options).await;
    assert!(first.is_ok());
    chat.history.push(answer("Working.", &[]));
    let same = compact_context_if_needed(&chat.history, &chat.options).await;
    assert!(same.is_ok());

    chat.options.system = "Another agent.".into();
    let error = compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap_err();
    assert_eq!(error.code, codes::CONTEXT_OVERFLOW);
    assert!(error.message.starts_with("stable prefix changed"));

    chat.history.reset_prefix();
    let again = compact_context_if_needed(&chat.history, &chat.options).await;
    assert!(again.is_ok());
}

#[test]
fn the_count_of_the_provider_corrects_the_estimate() {
    let folder = temp_dir();
    let chat = bench(&folder, 100_000, long_page(2, 400));
    let history = &chat.history;
    assert_eq!(history.calibrated_estimate(900), 900);
    history.record_provider_tokens(5_000, history.len());
    assert_eq!(history.calibrated_estimate(900), 5_000);
    history.push(person(&prose(400)));
    let grown = history.calibrated_estimate(900);
    assert!((5_300..5_700).contains(&grown), "{grown}");
    assert_eq!(history.calibrated_estimate(9_000), 9_000);
    history.edit().truncate(1);
    assert_eq!(history.calibrated_estimate(900), 900);
}

#[test]
fn one_call_is_cancelled_without_the_run() {
    let run = Abort::new();
    let calls = ToolCalls::default();
    let first = calls.open("a", &run);
    let second = calls.open("b", &run);
    assert_eq!(calls.running(), ["a", "b"]);
    assert!(calls.cancel("a"));
    assert!(!calls.cancel("a"));
    assert!(!calls.cancel("missing"));
    assert!(first.cancelled() && !second.cancelled() && !run.is_aborted());
    assert_eq!(first.signal().reason().unwrap().code, CALL_CANCELLED);

    // The same id again: the end of the old call must not hide the new one.
    let again = calls.open("a", &run);
    drop(first);
    assert_eq!(calls.running(), ["b", "a"]);
    calls.abort_all(&Error::cancelled());
    assert!(again.signal().is_aborted() && !again.cancelled());
    drop((second, again));
    assert!(calls.running().is_empty());
}
