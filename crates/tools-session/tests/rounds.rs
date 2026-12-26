use std::sync::{Arc, Mutex};

use fl_base::error::Code;
use fl_base::json::JsonObject;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::{ToolCall, ToolResult};
use fl_ports::testing::{tool_context, tool_limits};
use fl_ports::{Tool, ToolContext, ToolRegistry, ToolSpec};
use fl_tools_session::{Registry, RegistryOptions};
use serde_json::{Value, json};

/// Notes the call that starts it and works until it is stopped, which it takes for success.
struct Endless {
    spec: ToolSpec,
    started: Arc<Mutex<Vec<String>>>,
}

impl Tool for Endless {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn execute(&self, _: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let started = Arc::clone(&self.started);
        Box::pin(async move {
            let id = context.call_id.as_deref().unwrap_or_default().to_owned();
            started.lock().unwrap().push(id);
            context.signal.cancelled().await;
            Ok(ToolResult::ok("done".into()))
        })
    }
}

fn call(id: &str, name: &str) -> ToolCall {
    ToolCall {
        id: id.into(),
        name: name.into(),
        args: json!({}),
        extra_content: None,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn calls_of_a_round_start_in_order_and_a_stop_is_never_a_success() {
    let started = Arc::new(Mutex::new(Vec::new()));
    let spec = ToolSpec::new("endless", "Works on.", JsonObject::new());
    let tool = Endless {
        spec,
        started: Arc::clone(&started),
    };
    let registry = Registry::new(vec![Arc::new(tool)], RegistryOptions::new(tool_limits()));
    let ids: Vec<String> = (0..8).map(|id| id.to_string()).collect();
    for _ in 0..40 {
        let signal = Abort::new();
        let mut context = tool_context(&std::env::temp_dir().join("flecten-rounds"));
        context.signal = signal.clone();
        let round = ids.iter().map(|id| {
            let prepared = registry.prepare(&call(id, "endless")).ok().unwrap();
            registry.run(prepared, context.clone())
        });
        let round = futures_util::future::join_all(round);
        let stop = async {
            tokio::task::yield_now().await;
            signal.cancel();
        };
        let (results, ()) = tokio::join!(round, stop);
        assert_eq!(std::mem::take(&mut *started.lock().unwrap()), ids);
        for result in results {
            assert_eq!(result.error.as_deref(), Some("Tool aborted"));
        }
    }
}

/// Fails as the subsystem that it stands for.
struct Lost(ToolSpec);

impl Tool for Lost {
    fn spec(&self) -> &ToolSpec {
        &self.0
    }

    fn execute(&self, _: Value, _: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let error = Error::new(Code::new("unknown_sandbox"), "Unknown sandbox");
        Box::pin(async move { Err(error) })
    }
}

#[tokio::test]
async fn a_failure_keeps_the_code_of_its_subsystem() {
    let tool = Lost(ToolSpec::new("lost", "Fails.", JsonObject::new()));
    let registry = Registry::new(vec![Arc::new(tool)], RegistryOptions::new(tool_limits()));
    let prepared = registry.prepare(&call("1", "lost")).ok().unwrap();
    let context = tool_context(&std::env::temp_dir().join("flecten-rounds"));
    let result = registry.run(prepared, context).await;
    assert_eq!(result.data, Some(json!({ "errorCode": "unknown_sandbox" })));
}
