//! What the window does with modules: its commands and what they do to the settings.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use fl_base::{BoxFuture, Result};
use fl_events::Message;
use fl_events::command::{Command, RoutedCommand};
use fl_events::context_reference::ContextReference;
use fl_events::event::Event;
use fl_modules::{MODULE_COMMANDS, module_commands, read_module};
use fl_ports::{
    CommandInput, CommandReply, ConfigHost, EventListener, HistoryHold, JournalReplay, PoolUpdate,
    RecoveryWatch, SessionActivity, SessionPool, SessionUpdate, StampedListener, Subscription,
};
use fl_proto::modules::ModuleChange;
use fl_proto::summary_interaction::SummaryInteraction;
use serde_json::{Value, json};

use crate::support::{Workspace, pack, write};

/// A pool that only takes commands.
#[derive(Default)]
struct Pool(Mutex<Vec<RoutedCommand>>);

#[rustfmt::skip]
impl SessionPool for Pool {
    fn send(&self, command: RoutedCommand) -> BoxFuture<'static, Result<CommandReply>> {
        self.0.lock().unwrap().push(command);
        Box::pin(std::future::ready(Ok(CommandReply::Json(json!({ "ok": true })))))
    }
    fn subscribe(&self, _: EventListener) -> Subscription { unreachable!() }
    fn subscribe_stamped(&self, _: StampedListener) -> Subscription { unreachable!() }
    fn replay(&self, _: &str) -> JournalReplay { unreachable!() }
    fn publish(&self, _: Event) { unreachable!() }
    fn activity(&self) -> Vec<SessionActivity> { unreachable!() }
    fn is_busy(&self) -> bool { unreachable!() }
    fn busy(&self, _: &str) -> bool { unreachable!() }
    fn running(&self, _: &str) -> bool { unreachable!() }
    fn waits_for(&self, _: &str) -> bool { unreachable!() }
    fn focused(&self) -> Option<String> { unreachable!() }
    fn history(&self) -> Vec<Message> { unreachable!() }
    fn update(&self, _: PoolUpdate) { unreachable!() }
    fn update_session(&self, _: &str, _: SessionUpdate) { unreachable!() }
    fn flush(&self, _: Option<String>) -> BoxFuture<'static, Result<()>> { unreachable!() }
    fn close(&self, _: String) -> BoxFuture<'static, Result<()>> { unreachable!() }
    fn hold_history(&self, _: String) -> BoxFuture<'static, Result<Box<dyn HistoryHold>>> { unreachable!() }
    fn begin_recovery(&self) -> Box<dyn RecoveryWatch> { unreachable!() }
    fn resume(&self, _: String, _: String, _: Arc<dyn Fn() -> bool + Send + Sync>) -> BoxFuture<'static, Result<bool>> { unreachable!() }
    fn receive_summary_interaction(&self, _: &str, _: &str, _: SummaryInteraction) { unreachable!() }
    fn take_summary_context(&self, _: &str) -> Option<ContextReference> { unreachable!() }
    fn dispose(&self) -> BoxFuture<'static, ()> { unreachable!() }
}

async fn send(workspace: &Workspace, pool: &Arc<Pool>, command: Value) -> Result<Value> {
    let table = module_commands(workspace.modules.clone(), pool.clone());
    let reply = table.call(CommandInput::parse(command).unwrap()).await?;
    Ok(Value::Object(reply.unwrap()))
}

#[tokio::test]
async fn a_module_is_installed_trusted_switched_and_removed_through_commands() {
    let (workspace, pool) = (Workspace::new(), Arc::new(Pool::default()));
    let source = workspace.cwd.join("source");
    pack(
        &source,
        "hello",
        json!({ "styles": ["a.css"] }),
        &[("a.css", "")],
    );
    let change = async |fields: Value| {
        let mut command = json!({ "type": "modules.change", "requestId": "r1" });
        command
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        send(&workspace, &pool, command).await
    };
    let state = change(json!({ "operation": "install", "path": source }))
        .await
        .unwrap();
    let path = fl_base::paths::resolve(&workspace.cwd.join(".flecten/modules/hello"));
    let revision = read_module(&path).unwrap().revision;
    let expected = json!({
        "moduleState": {
            "revision": 1,
            "modules": [{
                "name": "hello", "version": "1.0.0", "description": "hello", "capabilities": [],
                "path": path, "revision": revision, "trusted": false, "enabled": false,
                "development": false, "interfaceEnabled": false, "requires": [],
                "contributions": {
                    "instructions": 0, "resources": 0, "servers": 0, "hooks": 0, "surfaces": 0,
                    "styles": 1,
                },
            }],
            "active": [], "surfaces": [], "interfaces": [], "services": [], "errors": [],
        },
    });
    assert_eq!(state, expected);

    let enable = json!({ "operation": "enable", "path": path, "enabled": true });
    let error = change(enable.clone()).await.unwrap_err();
    assert_eq!(error.message, "Trust the module before enabling it");
    let trust = json!({ "operation": "trust", "path": path, "revision": "stale" });
    let error = change(trust).await.unwrap_err();
    assert_eq!(
        error.message,
        "Module changed. Review its current revision."
    );
    let mut reviewed = enable;
    reviewed["revision"] = json!(revision);
    let view = &change(reviewed).await.unwrap()["moduleState"]["modules"][0];
    assert_eq!(
        (&view["enabled"], &view["interfaceEnabled"]),
        (&json!(true), &json!(true))
    );

    // Leaving development trusts what the folder holds then.
    let development = |on| json!({ "operation": "development", "path": path, "enabled": on });
    change(development(true)).await.unwrap();
    write(&path.join("a.css"), "body {}");
    let state = change(development(false)).await.unwrap();
    assert_eq!(state["moduleState"]["modules"][0]["trusted"], true);

    let off = json!({ "operation": "enable", "path": path, "enabled": false });
    let view = &change(off).await.unwrap()["moduleState"]["modules"][0];
    assert_eq!(
        (&view["enabled"], &view["interfaceEnabled"]),
        (&json!(false), &json!(false))
    );
    let state = change(json!({ "operation": "remove", "path": path }))
        .await
        .unwrap();
    assert_eq!(state["moduleState"]["modules"], json!([]));
    assert!(!path.exists());
    let section = workspace.settings.config().modules.clone().unwrap();
    assert!(section.dirs.is_empty() && section.trusted.is_empty());
    let error = change(json!({ "operation": "interface", "path": path, "enabled": true })).await;
    let missing = "Module is not installed or has an invalid manifest";
    assert_eq!(error.unwrap_err().message, missing);
}

#[tokio::test]
async fn an_installation_that_cannot_be_saved_leaves_nothing_behind() {
    let workspace = Workspace::new();
    let source = workspace.cwd.join("source");
    pack(&source, "hello", json!({}), &[]);
    let install = || ModuleChange::Install {
        path: "source".into(),
    };
    workspace.settings.fails.store(true, Ordering::Relaxed);
    assert!(workspace.modules.change(install()).await.is_err());
    assert!(!workspace.cwd.join(".flecten/modules/hello").exists());
    workspace.settings.fails.store(false, Ordering::Relaxed);
    assert_eq!(
        workspace
            .modules
            .change(install())
            .await
            .unwrap()
            .modules
            .len(),
        1
    );
}

#[tokio::test]
async fn the_marketplace_starts_with_the_bundled_catalog_alone() {
    let (workspace, pool) = (Workspace::new(), Arc::new(Pool::default()));
    let market = async |action: Value| {
        let mut command = json!({ "type": "modules.marketplace" });
        command
            .as_object_mut()
            .unwrap()
            .extend(action.as_object().unwrap().clone());
        send(&workspace, &pool, command).await
    };
    let listed = market(json!({ "action": "list", "refresh": true }))
        .await
        .unwrap();
    let expected = json!({
        "sources": [{ "id": "bundled", "name": "Flecten", "bundled": true }],
        "entries": [], "errors": [],
    });
    assert_eq!(listed["moduleMarketplace"], expected);
    let plain = json!({ "action": "addSource", "url": "http://catalog.example/index.json" });
    let error = market(plain).await.unwrap_err();
    assert!(
        error.message.contains("Use an HTTPS catalog URL"),
        "{error:?}"
    );
    let unknown = json!({
        "action": "install", "source": "bundled", "name": "gone", "revision": "a".repeat(64),
    });
    let error = market(unknown).await.unwrap_err();
    assert_eq!(
        error.message,
        "Module is unavailable. Reload the marketplace."
    );
}

#[tokio::test]
async fn calls_of_a_page_go_through_its_session() {
    let (workspace, pool) = (Workspace::new(), Arc::new(Pool::default()));
    let table = module_commands(workspace.modules.clone(), pool.clone());
    let mut names = MODULE_COMMANDS.to_vec();
    names.sort_unstable();
    assert_eq!(table.names(), names);
    let invoke = |note: String| {
        json!({
            "type": "modules.invoke", "sessionId": "chat", "name": "studio", "surface": "page",
            "revision": "r", "request": {
                "type": "flecten.module.request", "id": "1", "method": "call", "tool": "measure",
                "arguments": { "note": note },
            },
        })
    };
    let reply = send(&workspace, &pool, invoke("short".into()))
        .await
        .unwrap();
    assert_eq!(reply, json!({ "moduleResult": { "ok": true } }));
    let sent = pool.0.lock().unwrap().remove(0);
    assert_eq!(sent.session_id.as_deref(), Some("chat"));
    assert!(matches!(sent.command, Command::ModulesInvoke(input) if input.name == "studio"));
    let error = send(&workspace, &pool, invoke("long".repeat(16_000)))
        .await
        .unwrap_err();
    assert_eq!(error.message, "Module request exceeds 64 KB");
}
