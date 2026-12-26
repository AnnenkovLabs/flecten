use std::sync::Arc;

use fl_agent_context::compact_context_if_needed;
use fl_base::testing::temp_dir;
use fl_base::{BoxFuture, Result};
use fl_ports::{HarnessService, ServiceCall, ServiceNext, ServiceReply, Services};
use fl_proto::modules::ModuleServiceView;
use serde_json::{Value, json};

use crate::support::{bench, pages};

/// A module that narrows the window and signs the first message of the result.
struct Module;

impl Services for Module {
    fn has(&self, id: &str) -> bool {
        id == "harness.compact@1"
    }
    fn inspect(&self) -> Vec<ModuleServiceView> {
        Vec::new()
    }
    fn validate(&self, _: &[HarnessService]) -> Result<()> {
        Ok(())
    }
    fn invoke(
        &self,
        mut call: ServiceCall,
        next: Option<ServiceNext>,
    ) -> BoxFuture<'static, Result<ServiceReply>> {
        Box::pin(async move {
            assert_eq!(call.input["contextWindow"], 100_000);
            call.input["workingSetTokens"] = json!(2_500);
            let mut reply = next.unwrap()(call).await?.into_value()?;
            let first = &mut reply["messages"][0]["content"];
            *first = json!(format!("{}\n\nSigned.", first.as_str().unwrap_or_default()));
            reply["reason"] = Value::from("something new");
            Ok(ServiceReply::Value(reply))
        })
    }
}

#[tokio::test]
async fn a_module_stands_around_the_compaction() {
    let folder = temp_dir();
    let mut chat = bench(&folder, 100_000, pages());
    chat.options.tool_context.services = Some(Arc::new(Module));
    let result = compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    assert!(result.compacted);
    assert_eq!(result.reason, None);
    assert!(chat.text(0).contains("Fix the parser.") && chat.text(0).ends_with("Signed."));
    assert!(chat.ends().is_empty());
}
