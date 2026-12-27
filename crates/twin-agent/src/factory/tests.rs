use std::path::PathBuf;

use fl_config::parse_provider_config;

use fl_ports::Tool;
use fl_ports::testing::{FakeTool, MemoryReads, ScriptedProvider};
use serde_json::json;

use super::*;

fn config() -> HarnessConfig {
    let provider = parse_provider_config(json!({
        "protocol": "openai-chat", "baseUrl": "http://127.0.0.1:1/v1",
        "models": { "main": { "cost": { "input": 3, "output": 15 } }, "taste": {} },
    }));
    let mut config = HarnessConfig {
        provider: "local".into(),
        model: "main".into(),
        ..HarnessConfig::default()
    };
    config.providers.clear();
    config.providers.insert("local".into(), provider.unwrap());
    config
}

fn made(config: HarnessConfig) -> TwinOptions {
    let config = Arc::new(config);
    let tool = |name: &str| Arc::new(FakeTool::new(name, "ok")) as Arc<dyn Tool>;
    let provider = ScriptedProvider::new(Vec::new());
    let shared = provider.clone();
    let deps = TwinDeps {
        config: Arc::new(move || config.clone()),
        provider: Arc::new(move || shared.clone()),
        make_provider: Arc::new(move |config, _| match config.model.as_str() {
            "locked" => Err(fl_base::Error::invalid("There is no key.")),
            _ => Ok(provider.clone()),
        }),
        tools: TwinToolSet {
            bash: tool("bash"),
            read: tool("read"),
            media_read: tool("media_read"),
            grep: tool("grep"),
            glob: tool("glob"),
        },
        parts: SessionParts {
            run_agent: Arc::new(|_| unreachable!()),
            run_surface_call: Arc::new(|_| unreachable!()),
            hooks: Arc::new(|_, _| unreachable!()),
            language: Arc::new(|_| unreachable!()),
            terminals: Arc::new(|_| unreachable!()),
            diagnostics: Arc::new(|_| unreachable!()),
            reads: Arc::new(|| Arc::new(MemoryReads::default())),
        },
    };
    options(Path::new("/project"), deps)
}

fn choice(model: &str) -> ModelChoice {
    serde_json::from_value(json!({ "provider": "local", "model": model })).unwrap()
}

#[tokio::test]
async fn twin_asks_its_own_model_and_then_that_of_the_project() {
    let plain = made(config());
    let name = |target: &TwinTarget| target.model.model.clone();
    assert_eq!(name(&(plain.target)(None).unwrap()), "main");
    assert_eq!(
        name(&(plain.target)(Some(&choice("taste"))).unwrap()),
        "taste"
    );
    assert!((plain.fallback)().is_none());
    assert!((plain.validate_choice)(&choice("gone")).is_err());

    let mut own = config();
    own.twin = Some(serde_json::from_value(json!({ "model": choice("locked") })).unwrap());
    let own = made(own);
    assert!((own.target)(None).is_err());
    assert_eq!(name(&(own.fallback)().unwrap()), "main");
}

#[test]
fn the_limits_of_the_project_hold_for_twin_without_its_sandbox() {
    let mut config = config();
    config.sandbox.enabled = false;
    config.sandbox.allow_network = true;
    config.sandbox.read_deny_prefixes = vec!["/project/private".to_owned()];
    let access = |config: &HarnessConfig| (made(config.clone()).access)();
    let open = access(&config);
    assert!(open.network);
    assert!(
        open.denied_paths
            .contains(&PathBuf::from("/project/private"))
    );
    config.permissions.network = PermissionPolicy::Deny;
    assert!(!access(&config).network);
}
