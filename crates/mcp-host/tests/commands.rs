use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};

use fl_base::testing::temp_dir;
use fl_base::{BoxFuture, Result};
use fl_config::HarnessConfig;
use fl_mcp::connect_mcp_servers;
use fl_mcp_host::{
    AppExtensions, EXTENSION_COMMANDS, ExtensionApp, ExtensionRuntime, commands,
    deferred_extensions,
};
use fl_ports::{CommandInput, ConfigChange, ConfigHost};
use fl_skills::SkillCards;
use serde_json::{Value, json};

use crate::shell::Words;

struct App {
    cwd: PathBuf,
    config: Mutex<Arc<HarnessConfig>>,
    extensions: AppExtensions,
    cleared: Mutex<Vec<String>>,
}

impl ConfigHost for App {
    fn cwd(&self) -> PathBuf {
        self.cwd.clone()
    }

    fn config(&self) -> Arc<HarnessConfig> {
        self.config.lock().expect("config").clone()
    }

    fn commit(&self, change: ConfigChange, clear: Vec<String>) -> BoxFuture<'static, Result<()>> {
        let mut config = self.config.lock().expect("config");
        let result = change(&config).map(|next| *config = Arc::new(next));
        self.cleared.lock().expect("names").extend(clear);
        Box::pin(async move { result })
    }
}

impl ExtensionApp for App {
    fn extensions(&self) -> AppExtensions {
        self.extensions.clone()
    }

    fn refresh(&self) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn runs_unasked(&self, _tool: &str) -> bool {
        false
    }

    fn reload_skills(&self) -> BoxFuture<'static, Result<Value>> {
        Box::pin(async { Ok(json!([])) })
    }

    fn skill_cards(&self) -> SkillCards {
        panic!("not used")
    }
}

#[tokio::test]
async fn a_server_is_added_allowed_and_removed_through_the_commands() {
    let root = temp_dir();
    let cwd = root.join("").to_owned();
    let runtime = ExtensionRuntime::new(&cwd, Arc::new(Words));
    let mut extensions = deferred_extensions(Default::default(), Default::default(), None);
    extensions.mcp = Some(connect_mcp_servers(Default::default(), &cwd, runtime.options()).await);
    let app = Arc::new(App {
        cwd,
        config: Mutex::default(),
        extensions,
        cleared: Mutex::default(),
    });
    let weak: Weak<App> = Arc::downgrade(&app);
    runtime.listen(weak);
    let table = commands(&runtime);
    assert_eq!(table.names().len(), EXTENSION_COMMANDS.len());
    let call = |value: Value| {
        let answer = table.call(CommandInput::parse(value).expect("command"));
        async move {
            answer
                .await
                .map(|reply| Value::Object(reply.expect("a reply")))
        }
    };

    let detected = call(json!({ "type": "mcp.detect", "text": "https://mcp.linear.app/mcp" }))
        .await
        .expect("drafts");
    let added = call(json!({ "type": "mcp.add", "draft": detected["mcpDrafts"][0] }))
        .await
        .expect("added");
    assert_eq!(added["id"], "linear");
    assert_eq!(
        added["mcp"]["servers"][0]["target"],
        "https://mcp.linear.app/mcp"
    );

    call(json!({ "type": "mcp.access", "id": "linear", "tools": ["search"], "access": "allow" }))
        .await
        .expect("allowed");
    assert_eq!(
        app.config().permissions.rules[0].tool.as_deref(),
        Some("mcp_linear_search")
    );

    let removed = call(json!({ "type": "mcp.remove", "id": "linear" }))
        .await
        .expect("removed");
    assert_eq!(removed["mcp"]["servers"], json!([]));
    assert!(app.config().permissions.rules.is_empty());
    assert_eq!(*app.cleared.lock().expect("names"), ["mcp-server.linear"]);

    let unknown = call(json!({ "type": "mcp.detail", "id": "linear" }))
        .await
        .expect_err("gone");
    assert_eq!(unknown.message, "Unknown MCP server \"linear\"");
}
