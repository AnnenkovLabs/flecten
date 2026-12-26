//! Calls from the page of a module.

use std::sync::{Arc, Mutex};

use fl_base::{Abort, BoxFuture, Result};
use fl_events::hooks::HookDefinitions;
use fl_events::module_surface::{ModuleDelivery, ModuleSurfaceInput};
use fl_events::{Command, Message, ToolResult};
use fl_ports::testing::FakeTool;
use fl_ports::{
    HarnessService, ModuleSessionPort, ServiceCall, ServiceNext, ServiceReply, Services,
    ToolContext,
};
use fl_proto::modules::{ModuleFrameRequest, ModuleServiceView};
use serde_json::json;

use crate::support::{Chat, Gate, Model, ended, lock};

struct NoServices;

impl Services for NoServices {
    fn has(&self, _: &str) -> bool {
        false
    }

    fn inspect(&self) -> Vec<ModuleServiceView> {
        Vec::new()
    }

    fn validate(&self, _: &[HarnessService]) -> Result<()> {
        Ok(())
    }

    fn invoke(
        &self,
        _: ServiceCall,
        _: Option<ServiceNext>,
    ) -> BoxFuture<'static, Result<ServiceReply>> {
        unimplemented!("nothing here is offered")
    }
}

/// Hands every call of a page to one tool, which may wait for the end of the call.
struct OneTool {
    hangs: bool,
    closed: Arc<Mutex<Vec<String>>>,
}

impl ModuleSessionPort for OneTool {
    fn share_session<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn services(&self, _: Option<&str>) -> Arc<dyn Services> {
        Arc::new(NoServices)
    }

    fn prepare<'a>(&'a self, _: &'a str, _: &'a [Message], _: Abort) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn before_turn<'a>(
        &'a self,
        _: &'a str,
        _: &'a [Message],
        _: Abort,
    ) -> BoxFuture<'a, Result<Option<ModuleDelivery>>> {
        Box::pin(async { Ok(None) })
    }

    fn hooks(&self, _: &str) -> HookDefinitions {
        HookDefinitions::new()
    }

    fn invoke_surface(
        &self,
        input: ModuleSurfaceInput,
        context: ToolContext,
    ) -> BoxFuture<'static, Result<ToolResult>> {
        let hangs = self.hangs;
        Box::pin(async move {
            assert!(context.from_module_surface);
            if hangs {
                return Err(context.signal.cancelled().await);
            }
            let tool = Arc::new(FakeTool::new("weather_now", "sunny"));
            let tools = context.tools.clone().expect("tools");
            assert!(tools.resolve("bash").is_none());
            let args = json!(input.request.arguments);
            Ok(tools.invoke(tool, args, context).await)
        })
    }

    fn close<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<()>> {
        lock(&self.closed).push(session_id.to_owned());
        Box::pin(async { Ok(()) })
    }
}

fn request() -> Command {
    let request: ModuleFrameRequest = serde_json::from_value(json!({
        "type": "flecten.module.request", "id": "r1", "method": "call",
        "tool": "now", "arguments": {}
    }))
    .unwrap();
    Command::ModulesInvoke(Box::new(ModuleSurfaceInput {
        name: "weather".into(),
        surface: "main".into(),
        revision: "1".into(),
        request,
    }))
}

fn chat(model: &Arc<Model>, hangs: bool) -> (Chat, Arc<Mutex<Vec<String>>>) {
    let closed = Arc::<Mutex<Vec<String>>>::default();
    let modules = Arc::new(OneTool {
        hangs,
        closed: closed.clone(),
    });
    let chat = Chat::with(model, Vec::new(), |options, _| {
        options.modules = Some(modules)
    });
    (chat, closed)
}

#[tokio::test]
async fn a_page_calls_the_tool_of_its_module() {
    let (chat, closed) = chat(&Model::plain(), false);
    let reply = chat.send(request()).await.unwrap();
    assert_eq!(
        (&reply["ok"], &reply["output"]),
        (&json!(true), &json!("sunny"))
    );
    assert_eq!(
        chat.count("tool.started"),
        0,
        "the thread belongs to the model"
    );
    chat.session.dispose().await;
    assert_eq!(*lock(&closed), [chat.session.session_id().unwrap()]);
}

#[tokio::test]
async fn a_stop_ends_the_call_of_a_page() {
    let started = Gate::new();
    let (chat, _) = chat(&Model::held(&started, &Gate::new()), true);
    let running = chat.start("go");
    started.cancelled().await;
    let calling = chat.session.send(request());
    chat.stop(fl_events::command::StopMode::Force).await;
    let fl_ports::CommandReply::Json(reply) = calling.await.unwrap() else {
        panic!("a record");
    };
    assert_eq!(reply["error"], "Module request aborted");
    assert_eq!(reply["data"]["errorKind"], "aborted");
    ended(running.await);
}

#[tokio::test(start_paused = true)]
async fn a_call_without_progress_ends_after_five_minutes() {
    let (chat, _) = chat(&Model::plain(), true);
    let before = tokio::time::Instant::now();
    let reply = chat.send(request()).await.unwrap();
    assert_eq!(reply["error"], "Module execution timed out");
    assert_eq!(before.elapsed().as_secs(), 300);
}

#[tokio::test]
async fn a_chat_without_modules_refuses() {
    let chat = Chat::new(&Model::plain());
    let error = chat.send(request()).await.unwrap_err();
    assert_eq!(error.message, "Module runtime is unavailable");
}
