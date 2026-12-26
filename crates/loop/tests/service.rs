//! The run as a service of modules.

use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_events::Message;
use fl_ports::{HarnessService, LoopStop, ServiceCall, ServiceNext, ServiceReply, Services};
use serde_json::{Value, json};

use crate::support::{Chat, chat, says};

type Around =
    Arc<dyn Fn(ServiceCall, ServiceNext) -> BoxFuture<'static, Result<ServiceReply>> + Send + Sync>;

/// One module around the run.
struct Module(Around);

impl Services for Module {
    fn has(&self, id: &str) -> bool {
        id == HarnessService::Agent.as_str()
    }
    fn inspect(&self) -> Vec<fl_proto::modules::ModuleServiceView> {
        Vec::new()
    }
    fn validate(&self, _: &[HarnessService]) -> Result<()> {
        Ok(())
    }
    fn invoke(
        &self,
        call: ServiceCall,
        fallback: Option<ServiceNext>,
    ) -> BoxFuture<'static, Result<ServiceReply>> {
        (self.0)(call, fallback.expect("the loop itself"))
    }
}

fn with_module(around: Around) -> Chat {
    let mut chat = chat(vec![says("<summary>From the loop</summary>")], vec![]);
    chat.run.options.base.tool_context.services = Some(Arc::new(Module(around)));
    chat
}

#[tokio::test]
async fn a_module_changes_the_prompt_and_the_result() {
    let chat = with_module(Arc::new(|mut call, next| {
        Box::pin(async move {
            call.input["prompt"] = json!("changed request");
            let mut result = next(call).await?.into_value()?;
            result["summary"] = json!("Changed by the module");
            Ok(ServiceReply::Value(result))
        })
    }));
    let result = chat.go().await.unwrap();
    assert_eq!(result.summary, "Changed by the module");
    assert_eq!(result.stop_reason, LoopStop::Done);
    let sent = &chat.provider.requests()[0].messages;
    assert!(sent[0].content().starts_with("changed request"));
}

#[tokio::test]
async fn a_module_may_run_the_agent_itself() {
    let chat = with_module(Arc::new(|_, _| {
        Box::pin(async {
            Ok(ServiceReply::Value(json!({
                "stopReason": "end", "turns": 1, "summary": "Mine", "lastText": "Mine",
                "usage": {"input": 1, "output": 1, "cached": 0},
                "messages": [{"role": "user", "content": "mine"}],
            })))
        })
    }));
    let result = chat.go().await.unwrap();
    assert_eq!(result.summary, "Mine");
    assert!(chat.provider.requests().is_empty());
    assert_eq!(
        *chat.run.options.history.messages(),
        [Message::user("mine".to_owned())]
    );
}

#[tokio::test]
async fn a_module_cannot_change_the_system_prompt_or_answer_nonsense() {
    let chat = with_module(Arc::new(|mut call, next| {
        call.input["system"] = json!("another");
        next(call)
    }));
    let error = chat.go().await.unwrap_err();
    assert!(error.message.contains("must preserve the system prompt"));
    let chat = with_module(Arc::new(|_, _| {
        Box::pin(async { Ok(ServiceReply::Value(Value::Null)) })
    }));
    chat.go().await.unwrap_err();
}
