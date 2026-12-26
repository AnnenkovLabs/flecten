use std::sync::{Arc, Mutex};

use fl_delegation::subagents::{
    CreateSubagentRuntimeOptions, ParentRun, create_subagent_runtime, inherit_by_children,
};
use fl_events::subagent::SubagentSpec;
use fl_ports::{BudgetLimits, ClockView, RunClock, SubagentChildRequest, SubagentRunOptions};
use fl_proto::difficulty::Difficulty;
use fl_proto::reasoning_effort::ReasoningEffort;

use crate::support::{FOUND, Tools, answer, child, context, options, spec};

fn with_tools(allowed: &[&str]) -> Result<(), String> {
    let allowed_tools = allowed.iter().map(|name| (*name).to_owned()).collect();
    create_subagent_runtime(CreateSubagentRuntimeOptions {
        specs: Some(vec![SubagentSpec {
            allowed_tools,
            ..spec("scout")
        }]),
        definitions: Vec::new(),
        directories: Vec::new(),
        run_child: child(|_| async { Ok(answer(FOUND)) }),
        tools: Some(Arc::new(Tools(vec!["read", "grep"]))),
    })
    .map(drop)
    .map_err(|error| error.message)
}

#[test]
fn a_kind_with_an_unknown_or_a_repeated_tool_is_refused() {
    assert_eq!(with_tools(&["read"]), Ok(()));
    let unknown = "subagent \"scout\" allows unknown tool \"fly\". Available tools: read, grep.";
    assert_eq!(with_tools(&["fly"]), Err(unknown.to_owned()));
    let twice = "subagent \"scout\" lists tool \"read\" more than once.";
    assert_eq!(with_tools(&["read", "read"]), Err(twice.to_owned()));
}

struct Clock(&'static str);

impl RunClock for Clock {
    fn view(&self) -> ClockView {
        unimplemented!()
    }

    fn stop_ms(&self) -> Option<u64> {
        None
    }

    fn limits(&self, base: BudgetLimits) -> BudgetLimits {
        base
    }

    fn child(&self) -> Arc<dyn RunClock> {
        Arc::new(Clock("child"))
    }

    fn brief(&self) -> Option<String> {
        None
    }

    fn effort(
        &self,
        base: Option<ReasoningEffort>,
        _: Option<&[ReasoningEffort]>,
    ) -> Option<ReasoningEffort> {
        base
    }

    fn stamp(&self) -> String {
        self.0.to_owned()
    }
}

#[tokio::test]
async fn a_child_works_with_the_rights_the_time_and_the_reasoning_of_its_parent() {
    let seen: Arc<Mutex<Option<SubagentChildRequest>>> = Arc::default();
    let keep = seen.clone();
    let runtime = create_subagent_runtime(CreateSubagentRuntimeOptions {
        specs: Some(vec![spec("scout")]),
        definitions: Vec::new(),
        directories: Vec::new(),
        run_child: child(move |request| {
            *keep.lock().unwrap() = Some(request);
            async { Ok(answer(FOUND)) }
        }),
        tools: Some(Arc::new(Tools(vec!["read"]))),
    })
    .unwrap();
    let parent = ParentRun {
        provider: "openai".into(),
        model: "gpt".into(),
        variant: Some("fast".into()),
        reasoning: Some(ReasoningEffort::High),
        difficulty: Some(Difficulty::Flash),
        clock: Arc::new(Clock("parent")),
    };
    let invocation = inherit_by_children(runtime.factory, parent)(&context());
    let options = SubagentRunOptions {
        run_child: invocation.run_child,
        ..options(answer(""))
    };
    assert!(invocation.runner.run("scout", "inspect", options).await.ok);
    let request = seen.lock().unwrap().take().unwrap();
    assert!(request.flash);
    assert_eq!(request.clock.unwrap().stamp(), "child");
    let model = request.parent_model.unwrap();
    assert_eq!(
        (model.provider.as_str(), model.model.as_str()),
        ("openai", "gpt")
    );
    assert_eq!(model.reasoning, Some(ReasoningEffort::High));
    assert_eq!(model.variant.as_deref(), Some("fast"));
    let authorize = request.parent_authorize.unwrap();
    assert_eq!(authorize("read"), None);
    assert_eq!(authorize("bash").as_deref(), Some("bash is off in test"));
    assert_eq!(
        request.parent_folder.unwrap().cwd,
        context().cwd.to_path_buf()
    );
    assert!(request.approval_session_id.is_none(), "nobody can be asked");
}
