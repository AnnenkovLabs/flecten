//! What `github` refuses before it reaches GitHub.

use std::path::Path;
use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::ToolCall;
use fl_ports::testing::{tool_context, tool_limits};
use fl_ports::{
    GitHubRepo, PullCreate, PullCreated, PullDiff, PullListOptions, PullLogs, PullReads,
    PullRequests, PullReview, PullUpdate, ToolRegistry,
};
use fl_proto_services::git::{Pull, PullAct, PullDetail, PullLinks};
use fl_tools_session::{Registry, RegistryOptions, github_for_subagent, github_tool};
use serde_json::{Value, json};

struct Unreached;

fn reached<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T>> {
    Box::pin(async { Err(Error::internal("GitHub was reached")) })
}

impl PullRequests for Unreached {
    fn target<'a>(
        &'a self,
        _: &'a Path,
        _: Option<u64>,
        _: Abort,
    ) -> BoxFuture<'a, Result<(GitHubRepo, u64)>> {
        reached()
    }
    fn list<'a>(
        &'a self,
        _: &'a Path,
        _: PullListOptions,
        _: Abort,
    ) -> BoxFuture<'a, Result<(GitHubRepo, Vec<Pull>)>> {
        reached()
    }
    fn create<'a>(
        &'a self,
        _: &'a Path,
        _: &'a str,
        _: PullCreate,
        _: Abort,
    ) -> BoxFuture<'a, Result<PullCreated>> {
        reached()
    }
    fn act<'a>(
        &'a self,
        _: &'a GitHubRepo,
        _: PullAct,
        _: Option<&'a str>,
        _: Abort,
    ) -> BoxFuture<'a, Result<PullDetail>> {
        reached()
    }
    fn update<'a>(
        &'a self,
        _: &'a GitHubRepo,
        _: u64,
        _: PullUpdate,
        _: &'a str,
        _: Abort,
    ) -> BoxFuture<'a, Result<PullDetail>> {
        reached()
    }
    fn review<'a>(
        &'a self,
        _: &'a GitHubRepo,
        _: u64,
        _: PullReview,
        _: Abort,
    ) -> BoxFuture<'a, Result<PullDetail>> {
        reached()
    }
    fn set_watch<'a>(
        &'a self,
        _: &'a str,
        _: &'a GitHubRepo,
        _: u64,
        _: bool,
        _: Abort,
    ) -> BoxFuture<'a, Result<PullLinks>> {
        reached()
    }
}

impl PullReads for Unreached {
    fn view<'a>(
        &'a self,
        _: &'a GitHubRepo,
        _: u64,
        _: Abort,
    ) -> BoxFuture<'a, Result<PullDetail>> {
        reached()
    }
    fn diff<'a>(&'a self, _: &'a GitHubRepo, _: u64, _: Abort) -> BoxFuture<'a, Result<PullDiff>> {
        reached()
    }
    fn failed_logs<'a>(
        &'a self,
        _: &'a GitHubRepo,
        _: u64,
        _: Option<&'a str>,
        _: usize,
        _: Abort,
    ) -> BoxFuture<'a, Result<PullLogs>> {
        reached()
    }
}

#[tokio::test]
async fn an_incomplete_call_names_what_it_lacks() {
    let tool = github_tool(Arc::new(Unreached), Arc::new(Unreached));
    let registry = Registry::new(vec![tool.clone()], RegistryOptions::new(tool_limits()));
    let dir = fl_base::testing::temp_dir();
    let run = async |args: Value| {
        let call = ToolCall {
            id: "1".into(),
            name: "github".into(),
            args,
            extra_content: None,
        };
        let result = match registry.prepare(&call) {
            Ok(prepared) => registry.run(prepared, tool_context(&dir)).await,
            Err(refused) => *refused,
        };
        assert!(!result.ok && result.output.is_empty(), "{result:?}");
        result.error.unwrap()
    };
    let merge = json!({ "operation": "merge", "method": "squash", "headSha": "0123456789abcdef" });
    assert!(run(merge).await.contains("merge needs number."));
    assert!(
        run(json!({ "operation": "merge" }))
            .await
            .contains("number, method, headSha")
    );
    assert_eq!(
        run(json!({ "operation": "create" })).await,
        "create needs title, body."
    );
    let late = json!({ "operation": "create", "title": "T", "body": "B", "labels": ["a"], "reviewers": ["b"] });
    assert!(run(late).await.contains("labels, reviewers"));

    assert!(tool.spec().description.contains("Keep going:"));
    let own = github_for_subagent(&tool).unwrap();
    let told = &own.spec().description;
    assert!(!told.contains("Keep going:") && told.contains("written by other people"));
}
