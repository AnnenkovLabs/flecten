use std::sync::Arc;

use fl_agent_context::{
    CompactionCause, CompactionRequest, compact_context_if_needed, deep_keep_tokens,
    effective_working_set_limit,
};
use fl_base::hash::stable_id;
use fl_base::testing::temp_dir;
use fl_events::ImagePart;
use fl_ports::ShownRange;
use fl_ports::testing::text_turn;
use serde_json::json;

use crate::support::{answer, bench, long_page, output, page, person, prose, with_writer};

pub fn picture(name: &str, path: Option<&str>) -> ImagePart {
    ImagePart {
        media_type: "image/png".to_owned(),
        inline: None,
        path: path.map(str::to_owned),
        data: "AAAA".into(),
        name: Some(name.to_owned()),
        at_seconds: None,
        estimated_tokens: None,
    }
}

#[test]
fn the_working_set_follows_the_window() {
    assert_eq!(
        effective_working_set_limit(1_000_000, 16_000, None),
        650_000
    );
    assert_eq!(effective_working_set_limit(200_000, 16_000, None), 184_000);
    assert_eq!(effective_working_set_limit(300_000, 16_000, None), 204_000);
    let wide = effective_working_set_limit(1_000_000, 16_000, Some(300_000));
    assert_eq!(wide, 300_000);
    assert_eq!(
        effective_working_set_limit(9_000, 1_000, Some(20_000)),
        8_000
    );
    assert_eq!(deep_keep_tokens(100_000, 40_000), 10_000);
    assert_eq!(deep_keep_tokens(100, 40), 256);
}

#[tokio::test]
async fn a_new_result_gets_its_share_and_older_ones_stay() {
    let folder = temp_dir();
    let old = prose(9_000);
    let mut messages = vec![
        person("Look."),
        answer("", &[("old", "read", json!({}))]),
        output("old", "read", &old),
        answer(
            "",
            &[("bad", "bash", json!({})), ("new", "grep", json!({}))],
        ),
        output("bad", "bash", "failed"),
    ];
    let fresh = prose(30_000) + "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789 end";
    messages.push(output("new", "grep", &fresh));
    let chat = bench(&folder, 60_000, messages);
    compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();

    assert_eq!(chat.text(2), old);
    assert_eq!(chat.text(4), "failed");
    let cut = chat.text(5);
    assert!(cut.len() < fresh.len() * 2 / 3, "{}", cut.len());
    assert!(cut.contains("Tool result excerpt"));
    let name = format!("new-{}.log", stable_id(&fresh, 8));
    let log = folder.join("logs").join(name);
    assert!(cut.ends_with(&format!("[full output: {}]", log.display())));
    let saved = std::fs::read_to_string(log).unwrap();
    assert!(saved.contains("line 007499 abc") && saved.ends_with(" end"));
    assert!(!saved.contains("sk-ant-api03"));

    compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    assert_eq!(chat.text(5), cut);
}

#[tokio::test]
async fn a_quoted_pointer_does_not_count_as_saved_text() {
    let folder = temp_dir();
    let text = format!("a rule: \"[full output: /tmp/x.log]\"\n{}", prose(30_000));
    let messages = vec![
        person("Look."),
        answer("", &[("c", "grep", json!({}))]),
        output("c", "grep", &text),
    ];
    let chat = bench(&folder, 40_000, messages);
    compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    let name = format!("c-{}.log", stable_id(&text, 8));
    let log = folder.join("logs").join(name);
    assert_eq!(std::fs::read_to_string(&log).unwrap(), text);
    assert!(chat.text(2).ends_with(&format!("{}]", log.display())));
}

#[tokio::test]
async fn older_results_become_previews_before_anything_is_summarized() {
    let folder = temp_dir();
    let mut messages = long_page(12, 8_000);
    messages.push(answer("Read all.", &[]));
    let chat = bench(&folder, 100_000, messages.clone());
    let result = compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    assert!(!result.compacted);
    assert!(result.used < 98_000);
    assert!(chat.provider.requests().is_empty());

    let first = chat.text(2);
    let start = "[microcompacted: earlier read output trimmed to save context]\nline 000000 abc";
    assert!(first.starts_with(start), "{first}");
    let name = format!("c0-{}.log", stable_id(messages[2].content(), 8));
    let log = folder.join("logs").join(name);
    assert!(first.ends_with(&format!("\n...\n[full output: {}]", log.display())));
    assert_eq!(std::fs::read_to_string(log).unwrap(), messages[2].content());
    // The six newest results stay as they were.
    for at in [14, 16, 18, 20, 22, 24] {
        assert_eq!(chat.text(at), messages[at].content());
    }
}

#[tokio::test]
async fn previews_that_do_not_spare_a_summary_leave_the_cached_history_alone() {
    let folder = temp_dir();
    let mut messages = long_page(7, 1_000);
    messages.extend([answer("Read.", &[]), person("Next step.")]);
    let before = messages.clone();
    let mut chat = bench(&folder, 100_000, messages);
    chat.options.limits.working_set_tokens = Some(5_000);
    with_writer(&mut chat);
    chat.provider.push(text_turn(&page("Read the parser.")));
    let result = compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    assert!(result.compacted);
    let requests = chat.provider.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].messages[2], before[2]);
}

#[tokio::test]
async fn text_that_left_the_history_may_be_read_again() {
    let folder = temp_dir();
    let mut messages = long_page(12, 8_000);
    messages.push(answer("Read all.", &[]));
    let mut chat = bench(&folder, 100_000, messages);
    chat.options.tool_context.reads = Arc::new(fl_tool_util::ReadTracker::new());
    let reads = &chat.options.tool_context.reads;
    let range = ShownRange {
        path: "/a.rs",
        start: 1,
        end: 2,
    };
    reads.mark_range_shown(range, "one\ntwo\n");
    assert!(reads.was_range_shown(range, "one\ntwo\n"));
    compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    assert!(!reads.was_range_shown(range, "one\ntwo\n"));
}

#[tokio::test]
async fn a_refused_request_that_is_one_message_is_shortened() {
    let folder = temp_dir();
    let long = format!("START_USER\n{}\nEND_USER", "content ".repeat(4_000));
    let mut chat = bench(&folder, 200_000, vec![person(&long)]);
    chat.request(CompactionRequest {
        cause: Some(CompactionCause::OverflowDeep),
        ..CompactionRequest::default()
    });
    let result = compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    assert!(result.compacted && chat.text(0).len() < long.len());
    assert!(chat.text(0).contains("START_USER"));
}
