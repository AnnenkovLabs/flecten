use fl_base::Abort;
use fl_base::testing::temp_dir;
use fl_events::provider::{ModelEvent, ModelRequest};
use fl_ports::testing::{FakeTool, ScriptedProvider, text_turn, tool_context, tool_turn};
use fl_ports::{ModelProvider, ReadState, Tool};
use futures_util::StreamExt;
use serde_json::json;

#[tokio::test]
async fn a_script_plays_its_turns() {
    let provider = ScriptedProvider::new(vec![
        tool_turn(1, &[("read", json!({ "path": "a" }))]),
        text_turn("Done."),
    ]);
    let request = || ModelRequest {
        model: "m".into(),
        ..ModelRequest::default()
    };
    let first: Vec<_> = provider
        .stream(request(), Abort::new(), None)
        .collect()
        .await;
    assert!(matches!(&first[0], Ok(ModelEvent::ToolCall { id, .. }) if id == "call_1"));
    let signal = Abort::new();
    let mut second = provider.stream(request(), signal.clone(), None);
    assert!(matches!(
        second.next().await,
        Some(Ok(ModelEvent::Text { .. }))
    ));
    signal.cancel();
    assert!(
        second
            .next()
            .await
            .is_some_and(|event| event.is_err_and(|error| error.is_cancelled()))
    );
    let third: Vec<_> = provider
        .stream(request(), Abort::new(), None)
        .collect()
        .await;
    assert!(third[0].is_err());
    assert_eq!(provider.requests().len(), 3);
}

#[tokio::test]
async fn a_fake_context_runs_a_tool() {
    let folder = temp_dir();
    let context = tool_context(&folder);
    context.reads.record("a", "1");
    assert_eq!(context.reads.verify("a", "2"), ReadState::Changed);
    assert_eq!(context.owner_session(), "test");
    let result = FakeTool::new("read", "text")
        .execute(json!({}), context)
        .await
        .expect("a result");
    assert_eq!(result.output, "text");
}
