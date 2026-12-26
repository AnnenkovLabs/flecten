use std::sync::{Arc, Mutex};

use fl_delegation::subagents::{RegistryRunner, SubagentRegistry};
use fl_events::ToolCall;
use fl_events::subagent::{
    SubagentBudget, SubagentChildResult, SubagentRunResult, SubagentSpec, SubagentUsage,
};
use fl_ports::{SubagentChildRequest, SubagentRunOptions, SubagentRunner};
use serde_json::json;

use crate::support::{FOUND, answer, child, options, spec};

async fn run(spec: SubagentSpec, result: SubagentChildResult) -> SubagentRunResult {
    let runner = RegistryRunner::new(Arc::new(SubagentRegistry::new(vec![spec]).unwrap()));
    runner.run("scout", "inspect", options(result)).await
}

fn error(result: SubagentRunResult) -> String {
    assert!(!result.ok);
    result.error.expect("an error")
}

fn called(name: &str) -> ToolCall {
    ToolCall {
        id: "1".into(),
        name: name.into(),
        args: json!({}),
        extra_content: None,
    }
}

fn with_budget(budget: SubagentBudget) -> SubagentSpec {
    SubagentSpec {
        budget,
        ..spec("scout")
    }
}

#[tokio::test]
async fn a_child_gets_its_own_prompt_and_the_context_of_the_parent_apart() {
    let seen: Arc<Mutex<Option<SubagentChildRequest>>> = Arc::default();
    let keep = seen.clone();
    let run_child = child(move |request| {
        *keep.lock().unwrap() = Some(request);
        async { Ok(answer(FOUND)) }
    });
    let kind = SubagentSpec {
        allowed_tools: vec!["read".into()],
        ..spec("scout")
    };
    let runner = RegistryRunner::new(Arc::new(SubagentRegistry::new(vec![kind]).unwrap()));
    let parent_context = Some("The parent knows the parser.".to_owned());
    let options = SubagentRunOptions {
        run_child,
        parent_context,
        ..options(answer(""))
    };
    let result = runner.run("scout", "find the parser", options).await;
    assert_eq!(
        (result.ok, result.data),
        (true, Some(json!({"summary": "found it"})))
    );
    let request = seen.lock().unwrap().take().unwrap();
    assert_eq!(request.messages.len(), 1);
    assert_eq!(
        request.messages[0].as_user().unwrap().content,
        "find the parser"
    );
    assert_eq!(
        request.parent_context.as_deref(),
        Some("The parent knows the parser.")
    );
    assert_eq!(request.system_prompt, "You are Scout.");
    assert_eq!(request.allowed_tools, ["read"]);
}

#[tokio::test]
async fn a_run_past_its_limits_or_with_a_foreign_tool_fails_and_keeps_its_cost() {
    let limited = |max_turns, max_tokens, max_cost| {
        with_budget(SubagentBudget {
            max_turns,
            max_tokens,
            max_cost,
        })
    };
    let tokens = run(limited(None, Some(4), None), answer(FOUND)).await;
    assert_eq!((tokens.usage.input, tokens.usage.output), (2.0, 3.0));
    assert_eq!(
        error(tokens),
        "Subagent \"scout\" exceeded its token budget: 5 > 4."
    );
    let turns = SubagentChildResult {
        turns: Some(2),
        ..answer(FOUND)
    };
    let turns = run(limited(Some(1), None, None), turns).await;
    assert_eq!(
        error(turns),
        "Subagent \"scout\" exceeded its turn budget: 2 > 1."
    );
    let usage = SubagentUsage {
        cost: Some(0.02),
        ..SubagentUsage::default()
    };
    let cost = SubagentChildResult {
        usage,
        ..answer(FOUND)
    };
    let cost = run(limited(None, None, Some(0.01)), cost).await;
    assert_eq!(
        error(cost),
        "Subagent \"scout\" exceeded its cost budget: 0.02 > 0.01."
    );
    let tool = SubagentChildResult {
        tool_calls: vec![called("bash")],
        ..answer(FOUND)
    };
    let tool = run(spec("scout"), tool).await;
    let expected = "Subagent \"scout\" used a tool that is not allowed: bash. Allowed tools: none.";
    assert_eq!(error(tool), expected);
}

#[tokio::test]
async fn what_went_wrong_is_in_the_result() {
    let failed = SubagentChildResult {
        error: Some("provider failed".into()),
        ..answer("partial")
    };
    let failed = run(spec("scout"), failed).await;
    assert_eq!(failed.summary, "partial");
    assert_eq!(error(failed), "provider failed");
    let runner = RegistryRunner::new(Arc::new(
        SubagentRegistry::new(vec![spec("scout")]).unwrap(),
    ));
    let unknown = runner.run("ghost", "inspect", options(answer(FOUND))).await;
    assert_eq!(
        error(unknown),
        "Unknown subagent: ghost. Registered subagents: scout."
    );
    let blank = runner.run("scout", " \n", options(answer(FOUND))).await;
    assert_eq!(error(blank), "Subagent prompt is required.");
    let signal = fl_base::Abort::new();
    signal.cancel();
    let options = SubagentRunOptions {
        signal: Some(signal),
        ..options(answer(FOUND))
    };
    let cancelled = runner.run("scout", "inspect", options).await;
    assert_eq!(error(cancelled), "Subagent \"scout\" was cancelled.");
}
