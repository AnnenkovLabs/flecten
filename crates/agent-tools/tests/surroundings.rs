//! What an agent sees and changes around its chat: servers, terminals, settings and the window.

use std::sync::{Arc, Mutex};

use fl_base::Abort;
use fl_base::json::JsonObject;
use fl_ports::{CommandBus, CommandServer, OsSandbox, Reply, codes};
use fl_proto::agent_ui::AgentUiAction;
use serde_json::{Value, json};

use crate::harness::Harness;

#[tokio::test]
async fn a_broken_server_is_told_with_what_to_do_and_without_its_secrets() {
    let detail = "401 for request with Authorization: Bearer topsecretvalue123456\nsk-abcdefgh12345678\nCookie: session=hidden-cookie";
    let harness = Harness::new(move |_, _| {
        json!({ "mcp": {
            "servers": [{
                "id": "tracker", "name": "tracker", "kind": "remote", "enabled": true, "state": "failed",
                "target": "https://mcp.example.invalid/?key=url-secret", "tools": [],
                "problem": { "kind": "sign_in", "detail": detail },
            }],
            "authorizations": [], "catalogs": [],
        } })
    });
    let status = harness.output("s", "connector_status", json!({})).await;
    assert!(
        status.contains("state: failed") && status.contains("connector_sign_in"),
        "{status}"
    );
    for secret in [
        "topsecretvalue123456",
        "abcdefgh12345678",
        "hidden-cookie",
        "url-secret",
    ] {
        assert!(!status.contains(secret), "{status}");
    }
}

fn tab(agent: bool) -> Value {
    json!({
        "id": "t1", "ptyId": "p1", "owner": "user", "title": "Mine", "shell": "/bin/sh",
        "shellName": "sh", "cwd": "/work", "cols": 80, "rows": 24, "running": true,
        "exitCode": null, "signal": null, "createdAt": 0, "lastActivityAt": 0,
        "openedByAgent": agent,
    })
}

fn panel(agent: bool) -> Harness {
    Harness::new(move |_, args| {
        let tab = tab(agent);
        json!({ "terminal": {
            "data": if args["action"] == "read" { "$ echo first\r\nfirst\r\n" } else { "" },
            "cursor": 0, "epoch": 0, "reset": false, "running": true, "tab": tab, "tabs": [tab],
        } })
    })
}

#[tokio::test(start_paused = true)]
async fn an_agent_types_only_into_tabs_of_its_own_and_never_past_the_sandbox() {
    let stop = json!({ "tab": "t1" });
    let person = panel(false);
    let refused = person.output("s", "user_terminal_stop", stop.clone()).await;
    assert!(refused.contains("The user opened that tab"), "{refused}");
    let actions = |harness: &Harness| {
        let sent = harness.sent("ide.terminal").into_iter();
        sent.map(|args| args["action"].clone()).collect::<Vec<_>>()
    };
    assert_eq!(actions(&person), ["list"]);

    let own = panel(true);
    let typed = own
        .output("s", "user_terminal_run", json!({ "command": "echo first" }))
        .await;
    assert!(
        typed.contains("Typed into tab t1") && typed.contains("first"),
        "{typed}"
    );
    let written = &own.sent("ide.terminal")[1];
    assert_eq!(
        (&written["action"], &written["data"]),
        (&json!("write"), &json!("echo first\r"))
    );
    assert!(
        own.output("s", "user_terminal_stop", stop)
            .await
            .contains("Stopped tab t1")
    );

    let confined = panel(true);
    let mut context = confined.context("s");
    let sandbox = OsSandbox {
        enabled: true,
        ..OsSandbox::default()
    };
    context.boundary.os_sandbox = Some(Arc::new(sandbox));
    let args = json!({ "command": "echo no" });
    let refused = confined
        .run_in(context, "user_terminal_run", args)
        .await
        .0
        .expect("a result");
    assert!(!refused.ok && actions(&confined).is_empty());
}

/// Settings that keep what was saved last.
fn settings() -> Harness {
    let mut config = serde_json::to_value(fl_config::default_config()).expect("settings");
    config["provider"] = "p".into();
    config["model"] = "m".into();
    config["providers"] = json!({ "p": {
        "protocol": "openai-chat", "baseUrl": "http://localhost", "models": { "m": {}, "n": {} },
    } });
    let live = Mutex::new(config);
    Harness::new(move |name, args| {
        let mut live = live.lock().unwrap();
        if name == "settings.save" {
            *live = args["config"].clone();
        }
        json!({ "settings": { "config": *live } })
    })
}

#[tokio::test]
async fn an_agent_changes_one_setting_and_nothing_that_protects_the_person() {
    let harness = settings();
    let change = |setting: &str, current: &str, value: Value| json!({ "setting": setting, "currentValue": current, "value": value });
    for setting in [
        "access",
        "accessMode",
        "permissions",
        "permissions.default",
        "sandbox.enabled",
        "sandboxes",
        "trust",
        "hooks",
        "mcp.servers",
        "modules",
        "skills.trust",
        "providers",
        "providers.p.apiKey",
        "providers.p.baseUrl",
        "terminal.shell",
        "voice.local.model",
        "update.feedUrl",
        "__proto__.x",
    ] {
        let args = change(setting, "default", json!("true"));
        let refused = harness
            .run("s", "settings_change", args)
            .await
            .0
            .expect_err(setting);
        assert!(
            refused.message.contains("cannot be set here"),
            "{setting}: {}",
            refused.message
        );
    }
    let wrong = harness.run(
        "s",
        "settings_change",
        change("ui.sendShortcut", "x", json!("enter")),
    );
    let wrong = wrong.await.0.expect_err("the old value is wrong").message;
    assert!(wrong.contains("is enter, not x"), "{wrong}");
    let high = harness.run(
        "s",
        "settings_change",
        change("sessions.maxConcurrent", "4", json!("99")),
    );
    let high = high.await.0.expect_err("too many").message;
    assert!(high.contains("1 to 16"), "{high}");
    assert!(harness.sent("settings.save").is_empty());

    let worker = json!({
        "setting": "conversation.worker", "currentValue": "default", "provider": "p", "model": "n",
    });
    let (done, risk) = harness.run("s", "settings_change", worker).await;
    assert!(done.expect("a result").ok);
    assert_eq!(
        risk.expect("asked").detail,
        "conversation.worker: from default to p/n"
    );
    // A number means the same as its text.
    let (done, risk) = harness
        .run(
            "s",
            "settings_change",
            change("checkpoints.keep", "500", json!(50)),
        )
        .await;
    assert!(done.expect("a result").ok);
    assert_eq!(
        risk.expect("asked").detail,
        "checkpoints.keep: from 500 to 50"
    );
    let saved = harness.sent("settings.save");
    let (first, last) = (&saved[0], &saved[1]["config"]);
    assert_eq!(
        last["conversation"]["worker"],
        json!({ "provider": "p", "model": "n" })
    );
    assert_eq!(last["checkpoints"]["keep"], 50);
    assert_eq!(last["providers"], first["baseline"]["providers"]);
}

/// Two windows that both answer an action.
struct Windows(std::sync::Weak<fl_agent_tools::AgentHost>);

impl CommandServer for Windows {
    fn command(
        &self,
        _: &str,
        _: JsonObject,
    ) -> fl_base::BoxFuture<'static, fl_base::Result<Reply>> {
        Box::pin(async { Ok(None) })
    }
    fn broadcast(&self, message: Value) {
        let host = self.0.upgrade().expect("a host");
        for answer in [
            json!({ "id": message["id"], "ok": true, "data": { "from": "first" } }),
            json!({ "id": message["id"], "ok": false, "error": "second" }),
        ] {
            host.answer(serde_json::from_value(answer).expect("an answer"));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_first_window_that_answers_counts_and_silence_ends() {
    let silent = Harness::new(|_, _| json!({}));
    let ask = |host: &dyn CommandBus| host.ui("s", AgentUiAction::Layout, Abort::new());
    let unanswered = ask(&*silent.host).await.expect_err("nobody");
    assert_eq!(unanswered.code, codes::NO_WINDOW);
    let _attached = silent
        .host
        .attach(Arc::new(Windows(Arc::downgrade(&silent.host))));
    assert_eq!(
        ask(&*silent.host).await.expect("an answer")["from"],
        "first"
    );
}

#[tokio::test]
async fn a_shown_file_is_in_the_project() {
    let harness = Harness::new(|_, _| json!({}));
    let (told, _) = harness
        .run("s", "show_in_file_manager", json!({ "path": "../x" }))
        .await;
    assert!(told.unwrap_err().message.contains("outside this project"));
}

#[tokio::test]
async fn the_commands_of_the_browser_are_for_the_person_only() {
    let harness = settings();
    for name in ["browser", "browser.library"] {
        let error = harness
            .host
            .command(name, JsonObject::new())
            .await
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("Only the person can use {name}.")
        );
    }
}

#[test]
fn a_note_is_one_line() {
    let harness = Harness::new(|_, _| json!({}));
    let note = harness.tool("notify_user");
    for (message, fits) in [("Done", true), ("one\ntwo", false)] {
        assert_eq!(
            note.refine(json!({ "message": message })).is_ok(),
            fits,
            "{message}"
        );
    }
}
