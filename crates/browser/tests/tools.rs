//! The tools as the model calls them, with the real rules of permissions.

use std::fs;
use std::sync::{Arc, Mutex};

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_browser::{BrowserOptions, BrowserService, browser_command, browser_tools, library_command};
use fl_browser_extensions::Fetch;
use fl_events::ToolResult;
use fl_events::approval::{
    ApprovalChoice, ApprovalOutcome, ApprovalPrompt, ApprovalResolver, PermissionAction,
    PermissionPolicy, PermissionRule,
};
use fl_policy::{RuleEngine, RuleEngineOptions};
use fl_ports::testing::{FakeTool, tool_context};
use fl_ports::{ApprovalGate, PermissionEngine, Tool, ToolContext};
use serde_json::{Value, json};

use crate::common::{bench, library};

/// Records what the person was asked, and gives the answer that is set.
struct Person {
    asked: Mutex<Vec<ApprovalPrompt>>,
    answer: Mutex<ApprovalChoice>,
}

struct Gate(Arc<Person>);

impl ApprovalGate for Gate {
    fn wait(
        &self,
        prompt: ApprovalPrompt,
        _: Abort,
        _: Option<Arc<dyn PermissionEngine>>,
    ) -> BoxFuture<'static, Result<ApprovalOutcome>> {
        self.0.asked.lock().unwrap().push(prompt);
        let choice = *self.0.answer.lock().unwrap();
        Box::pin(async move {
            Ok(ApprovalOutcome {
                choice,
                by: ApprovalResolver::User,
                feedback: None,
            })
        })
    }
}

struct Chat {
    tools: Vec<Arc<dyn Tool>>,
    context: ToolContext,
    person: Arc<Person>,
}

impl Chat {
    fn new(service: &Arc<BrowserService>, cwd: &std::path::Path) -> Self {
        let person = Arc::new(Person {
            asked: Mutex::default(),
            answer: Mutex::new(ApprovalChoice::Deny),
        });
        let mut context = tool_context(cwd);
        let engine = RuleEngine::new(
            RuleEngineOptions {
                rules: vec![PermissionRule {
                    path_prefix: Some(cwd.to_string_lossy().into_owned()),
                    ..PermissionRule::new(PermissionAction::Read, PermissionPolicy::Allow)
                }],
                ..RuleEngineOptions::default()
            },
            None,
            None,
        );
        context.permissions = Some(Arc::new(engine));
        context.approvals = Some(Arc::new(Gate(Arc::clone(&person))));
        let write = Arc::new(FakeTool::new("write", "saved"));
        Self {
            tools: browser_tools(service, write).unwrap(),
            context,
            person,
        }
    }

    async fn run(&self, name: &str, args: Value) -> ToolResult {
        let mut tools = self.tools.iter();
        let tool = tools.find(|tool| tool.spec().name == name).unwrap();
        let args = tool.refine(args).unwrap();
        tool.execute(args, self.context.clone()).await.unwrap()
    }

    fn allow(&self) {
        *self.person.answer.lock().unwrap() = ApprovalChoice::AllowOnce;
    }

    /// The details of every question so far.
    fn asked(&self) -> Vec<String> {
        let asked = self.person.asked.lock().unwrap();
        let details = asked.iter().map(|prompt| {
            let risk = prompt.request.risks.first();
            risk.map(|risk| risk.detail.clone()).unwrap_or_default()
        });
        details.collect()
    }
}

struct Offline;

impl Fetch for Offline {
    fn get(&self, _: String, _: Abort) -> BoxFuture<'static, Result<Vec<u8>>> {
        Box::pin(async { Err(Error::invalid("No network.")) })
    }
}

fn alone(dir: &std::path::Path) -> Arc<BrowserService> {
    let mut options = BrowserOptions::new(library(dir), dir.to_path_buf(), Arc::new(|_| {}));
    options.fetch = Arc::new(Offline);
    BrowserService::new(options)
}

fn error(result: &ToolResult) -> &str {
    result.error.as_deref().unwrap_or_default()
}

#[tokio::test]
async fn installing_asks_with_the_permissions_and_keeps_the_persons_folder() {
    let dir = fl_base::testing::temp_dir();
    let service = alone(&dir);
    let chat = Chat::new(&service, dir.as_ref());
    let manifest = dir.join("mine/manifest.json");
    fs::create_dir_all(dir.join("mine")).unwrap();
    let write = |permissions: Value| {
        let text = json!({
            "manifest_version": 3, "name": "Mine", "version": "1.0", "permissions": permissions,
        });
        fs::write(&manifest, text.to_string()).unwrap();
    };
    write(json!(["cookies"]));
    let run = |args: Value| chat.run("browser_extensions", args);

    // Without a certain pair nothing is installed, and the choices come back.
    let offered = run(json!({ "operation": "install", "from": "mine" })).await;
    assert!(offered.output.contains("other: \"adapt\""), "{offered:?}");
    assert!(chat.asked().is_empty());
    let refused = json!({ "operation": "install", "from": "mine", "browsers": "chrome" });
    assert_eq!(
        error(&run(refused).await),
        "The person did not approve this."
    );
    assert!(service.extensions.list().unwrap().is_empty());
    chat.allow();
    let both = json!({ "operation": "install", "from": "mine", "other": "adapt" });
    assert!(run(both).await.ok);
    let asked = chat.asked();
    assert_eq!(
        asked.last().unwrap(),
        "Chrome and Firefox: Read and change cookies"
    );
    let id = service.extensions.list().unwrap().remove(0).id;
    let opened = run(json!({ "operation": "open", "id": id })).await;
    assert!(error(&opened).contains("devtools mode"));

    // Only what is new is asked about when the folder is read again.
    assert!(run(json!({ "operation": "reload", "id": id })).await.ok);
    assert_eq!(chat.asked().len(), asked.len());
    write(json!(["cookies", "history"]));
    assert!(run(json!({ "operation": "reload", "id": id })).await.ok);
    let asked = chat.asked();
    assert_eq!(
        asked.last().unwrap(),
        "Read and change your browsing history"
    );

    let removed = run(json!({ "operation": "remove", "id": id })).await;
    assert_eq!(removed.output, "Removed Mine.");
    assert!(manifest.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_agent_opens_reads_and_saves_what_the_page_loaded() {
    let page = "<title>Shop</title><h1>Prices</h1><p>Tea 5 EUR</p><button>Buy</button>";
    let Some(bench) = bench(&[("/", page)]).await else {
        return;
    };
    let chat = Chat::new(&bench.service, bench.dir.as_ref());
    // Nothing is open yet: a tool says so, and the window hears of no browser.
    assert!(!chat.run("browser_look", json!({})).await.ok);

    let args = json!({ "mode": "devtools", "url": bench.url("/").replace("http://", "") });
    let opened = chat.run("browser_open", args).await;
    assert!(
        opened.ok && opened.output.contains("button \"Buy\""),
        "{opened:?}"
    );
    let notice = opened.notice.unwrap();
    assert!(notice.contains("Tools of devtools mode: browser_go, browser_look,"));
    let data = opened.data.unwrap();
    assert_eq!(
        (
            data["kind"].as_str(),
            data["loaded"].as_array().unwrap().len()
        ),
        (Some("tool_search"), 19)
    );
    assert!(data["note"].as_str().unwrap().contains("Buy"));

    let read = chat.run("browser_read", json!({ "find": "eur" })).await;
    let text = "Title: Shop\n\n# Prices\nTea 5 EUR\nBuy";
    assert!(read.output.ends_with(text), "{read:?}");
    let outside = json!({ "steps": [{ "do": "upload", "ref": "e1", "paths": [fl_base::testing::absolute("/etc/hostname")] }] });
    let outside = chat.run("browser_act", outside).await;
    assert!(
        error(&outside).starts_with(&format!(
            "The browser may not read {}.",
            fl_base::testing::absolute("/etc/hostname")
        )),
        "{outside:?}"
    );
    let failed = chat
        .run("browser_script", json!({ "code": "nothing.here" }))
        .await;
    assert!(
        error(&failed).contains("nothing is not defined"),
        "{failed:?}"
    );
    let shot = chat.run("browser_shot", json!({})).await;
    assert_eq!(error(&shot), "A picture needs session media storage.");
    let listed = chat.run("browser_network", json!({})).await;
    assert!(listed.ok, "{listed:?}");
    let id = listed.output.split_once("\n#").unwrap().1;
    let id: u32 = id.split(' ').next().unwrap().parse().unwrap();
    let save = json!({ "id": id, "saveTo": "page.html" });
    let saved = chat.run("browser_network", save).await;
    assert_eq!(saved.output, "saved", "{saved:?} {listed:?}");
    let history = chat.run("browser_history", json!({ "find": "shop" })).await;
    assert!(
        history.output.contains(" agent  Shop  http://127.0.0.1"),
        "{history:?}"
    );

    // The agent drives, so the window only watches.
    let command = |mut command: Value| {
        command["sessionId"] = json!("test");
        browser_command(&bench.service, command)
    };
    let refused = command(json!({ "action": "close" })).await.unwrap_err();
    assert_eq!(
        refused.message,
        "The agent has control of this browser. Take control first."
    );
    let taken = json!({ "action": "control", "holder": "person" });
    assert_eq!(command(taken).await.unwrap()["state"]["control"], "person");
    let tab = json!({ "action": "tab", "operation": "new" });
    assert_eq!(command(tab).await.unwrap(), json!({}));
    // The core passes a piece of a chosen file on; a choice that is over takes nothing.
    let piece = json!({ "file": 0, "name": "a.txt", "mimeType": "text/plain", "data": "YQ==" });
    let files = json!({ "action": "files", "id": "gone", "piece": piece, "end": "send" });
    assert_eq!(command(files).await.unwrap(), json!({}));
    let closed = command(json!({ "action": "close" })).await.unwrap();
    assert_eq!(closed, json!({ "state": null }));
    bench.dispose().await;
}

#[tokio::test]
async fn the_window_keeps_logins_and_settings_without_a_browser() {
    let dir = fl_base::testing::temp_dir();
    let service = alone(&dir);
    let command = |command: Value| browser_command(&service, command);
    let library = |command: Value| library_command(&service, command);

    let state = json!({ "action": "state", "sessionId": "a" });
    let fresh = json!({ "state": null, "offerImport": true });
    assert_eq!(command(state.clone()).await.unwrap(), fresh);
    let logs = json!({ "action": "logs", "sessionId": "a", "source": "console", "after": 0 });
    assert_eq!(command(logs).await.unwrap(), json!({ "logs": [] }));
    let pause = json!({ "action": "pause", "sessionId": "a" });
    assert_eq!(command(pause).await.unwrap(), json!({ "state": null }));
    let csv = "url,username,password\nhttps://shop.test/login,ann,secret-1\n";
    let imported = json!({ "action": "logins.importFile", "text": csv });
    let imported = command(imported).await.unwrap();
    assert_eq!(imported["imported"]["passwords"], 1);
    assert_eq!(command(state).await.unwrap()["offerImport"], false);
    let sites = command(json!({ "action": "logins.list" })).await.unwrap();
    assert_eq!(sites["sites"][0]["site"], "shop.test");

    let logins = json!({ "action": "logins.list", "find": "shop" });
    let logins = library(logins).await.unwrap();
    let id = logins["logins"][0]["id"].clone();
    let secret = json!({ "action": "logins.reveal", "id": id, "what": "password" });
    assert_eq!(
        library(secret).await.unwrap()["secret"]["value"],
        "secret-1"
    );
    let left = json!({ "action": "logins.delete", "ids": [id] });
    assert_eq!(library(left).await.unwrap(), json!({ "logins": [] }));
    let named = json!({ "action": "profiles.save", "name": " Work " });
    let named = library(named).await.unwrap();
    assert_eq!(named["profiles"][1]["name"], "Work");

    let wrong = json!({ "action": "privacy.save", "privacy": { "historyDays": 9_999 } });
    let wrong: Error = library(wrong).await.unwrap_err();
    assert!(
        wrong.message.contains("privacy.historyDays"),
        "{}",
        wrong.message
    );
    let wrong =
        json!({ "action": "input", "sessionId": "a", "input": { "kind": "key", "key": "" } });
    let wrong = command(wrong).await.unwrap_err();
    assert!(wrong.message.contains("input.key"), "{}", wrong.message);
    service.dispose().await;
}
