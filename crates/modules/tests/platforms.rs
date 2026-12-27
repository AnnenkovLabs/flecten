//! Services of modules, in real processes.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::{Abort, Error, codes};
use fl_modules::MODULE_FAILED;
use fl_ports::{HarnessService, ModuleSessionPort, ServiceCall, ServiceNext, ServiceReply};
use fl_proto::modules::ModuleChange;
use futures_util::StreamExt;
use serde_json::{Value, json};

use crate::support::{Workspace, call, wait_for, write};

pub async fn platform(workspace: &Workspace, name: &str, scope: &str, code: &str) {
    let platform = json!({ "platform": { "entry": "platform.mjs", "scope": scope } });
    workspace
        .add(name, platform, &[("platform.mjs", code)])
        .await;
}

/// A module of `tests/fixtures/modules`.
async fn example(workspace: &Workspace, name: &str) {
    let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/modules");
    let install = ModuleChange::Install {
        path: format!("{fixtures}/{name}"),
    };
    workspace.modules.change(install).await.unwrap();
    workspace
        .trust(&workspace.cwd.join(".flecten/modules").join(name))
        .await;
}

/// A built-in step that answers with `value`.
pub fn step(answer: impl Fn(ServiceCall) -> ServiceReply + Send + Sync + 'static) -> ServiceNext {
    Arc::new(move |call| Box::pin(std::future::ready(Ok(answer(call)))))
}

pub fn model_input() -> Value {
    json!({
        "provider": "test",
        "request": {
            "model": "m", "system": "s", "messages": [], "tools": [], "maxTokens": 10,
        },
    })
}

pub async fn stream(
    workspace: &Workspace,
    session: Option<&str>,
    call: ServiceCall,
    fallback: Option<ServiceNext>,
) -> futures_util::stream::BoxStream<'static, fl_base::Result<Value>> {
    let services = workspace.runtime().services(session);
    match services.invoke(call, fallback).await.unwrap() {
        ServiceReply::Stream(stream) => stream,
        ServiceReply::Value(value) => panic!("no stream but {value}"),
    }
}

#[tokio::test]
async fn a_module_keeps_the_journal_of_the_project() {
    let workspace = Workspace::new();
    example(&workspace, "sqlite-journal").await;
    let runtime = workspace.runtime();
    runtime.prepare_project(&Abort::new()).await.unwrap();
    assert_eq!(runtime.state(None).await.unwrap().errors, []);
    let services = runtime.services(None);
    assert!(services.has(HarnessService::Storage.as_str()));
    let ask = async |request: Value| {
        let reply = services
            .invoke(call("harness.storage@1", request), None)
            .await?;
        reply.into_value()
    };
    let prompt = "  Keep this\nword for word.  ";
    let event = json!({
        "type": "session.started", "sessionId": "ledger", "provider": "p", "model": "m",
        "prompt": prompt,
    });
    let append = json!({ "operation": "append", "event": event });
    assert_eq!(ask(append).await.unwrap(), Value::Null);
    let saved = ask(json!({ "operation": "read", "sessionId": "ledger" }))
        .await
        .unwrap();
    assert_eq!((&saved[0]["event"], &saved[0]["seq"]), (&event, &json!(1)));
    let error = ask(json!({ "operation": "delete", "sessionId": "gone" }))
        .await
        .unwrap_err();
    assert_eq!(
        (error.code, error.message.as_str()),
        (MODULE_FAILED, "Unknown session")
    );
    assert!(
        workspace
            .cwd
            .join(".flecten/module-journal.sqlite")
            .exists()
    );
    runtime.dispose().await;
}

#[tokio::test]
async fn a_module_runs_the_agent_with_a_service_of_another_one() {
    let workspace = Workspace::new();
    example(&workspace, "frame-service").await;
    example(&workspace, "frame-workflow").await;
    write(
        &workspace.cwd.join("trailer-brief.json"),
        r#"{ "seconds": 2, "fps": 24 }"#,
    );
    workspace.activate("chat", "frame-workflow").await.unwrap();
    let services = workspace.runtime().services(Some("chat"));
    assert!(
        !workspace
            .runtime()
            .services(Some("other"))
            .has("harness.agent@1")
    );
    let input = json!({
        "prompt": "Compute", "sessionId": "chat", "system": "s", "tools": [], "messages": [],
        "maxTurns": 4,
    });
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut run = call("harness.agent@1", input);
    let sink = Arc::clone(&events);
    run.live.emit = Some(Arc::new(move |event| sink.lock().unwrap().push(event)));
    run.live.context = Some(workspace.context("chat"));
    let result = services
        .invoke(run.clone(), None)
        .await
        .unwrap()
        .into_value()
        .unwrap();
    assert_eq!(result["summary"], "2s at 24 fps: 48 frames.");
    assert_eq!(
        result["messages"][0],
        json!({ "role": "user", "content": "Compute" })
    );
    assert_eq!(events.lock().unwrap().len(), 5);

    let stop = Abort::new();
    stop.cancel();
    run.live.stop = Some(stop);
    let result = services
        .invoke(run, None)
        .await
        .unwrap()
        .into_value()
        .unwrap();
    assert_eq!(result["stopReason"], "stopped");
    let path = workspace.cwd.join(".flecten/modules/frame-service");
    let path = path.to_string_lossy().into_owned();
    let off = ModuleChange::Enable {
        path,
        enabled: false,
        revision: None,
    };
    workspace.modules.change(off).await.unwrap();
    workspace
        .runtime()
        .prepare("chat", &[], Abort::new())
        .await
        .unwrap();
    assert!(workspace.active("chat").await.is_empty());
}

/// A model that waits for the file `release` in its first version.
fn model(version: &str) -> String {
    let code = "export default async ({ services, contracts, effect, workspace, moduleRoot, signal }) => {
        await effect(() => async () => { await Bun.write(workspace + '/closed-V1', String(signal.aborted)); });
        services.replace(contracts.model, async (_request, abort) => (async function* () {
            yield { type: 'text', delta: moduleRoot };
            while ('V1' === 'V1' && !(await Bun.file(workspace + '/release').exists())) {
                abort.throwIfAborted();
                await Bun.sleep(5);
            }
            yield { type: 'text', delta: 'V1' };
        })());
    }";
    code.replace(
        "'V1' === 'V1'",
        if version == "V1" { "true" } else { "false" },
    )
    .replace("V1", version)
}

#[tokio::test]
async fn a_reload_waits_for_running_streams_keeps_what_worked_and_follows_trust() {
    let workspace = Workspace::new();
    let runtime = workspace.runtime();
    platform(&workspace, "studio", "project", &model("V1")).await;
    let root = workspace.folder("studio");
    let path = root.to_string_lossy().into_owned();
    let development = ModuleChange::Development {
        path: path.clone(),
        enabled: true,
    };
    workspace.modules.change(development).await.unwrap();
    let ask = || call("harness.model@1", model_input());
    let mut running = stream(&workspace, None, ask(), None).await;
    let copy = running.next().await.unwrap().unwrap()["delta"]
        .as_str()
        .map(PathBuf::from);
    let copy = copy.unwrap();

    write(&root.join("platform.mjs"), &model("V2"));
    workspace.reread().await;
    runtime.prepare_project(&Abort::new()).await.unwrap();
    assert!(!workspace.cwd.join("closed-V1").exists() && copy.exists());
    write(&workspace.cwd.join("release"), "");
    assert_eq!(running.next().await.unwrap().unwrap()["delta"], "V1");
    assert!(running.next().await.is_none());
    drop(running);
    wait_for("the end of the old module", || !copy.exists()).await;
    let closed = std::fs::read_to_string(workspace.cwd.join("closed-V1")).unwrap();
    assert_eq!(closed, "true");

    write(
        &root.join("platform.mjs"),
        "export default () => { throw new Error('PLATFORM_FAILED') }",
    );
    workspace.reread().await;
    let state = runtime.state(None).await.unwrap();
    let error = &state.errors[0];
    assert_eq!(
        (error.path.as_str(), error.message.as_str()),
        ("project services", "PLATFORM_FAILED")
    );
    let texts: Vec<_> = stream(&workspace, None, ask(), None).await.collect().await;
    assert_eq!(texts[1].as_ref().unwrap()["delta"], "V2");
    let off = ModuleChange::Enable {
        path,
        enabled: false,
        revision: None,
    };
    assert!(
        workspace
            .modules
            .change(off)
            .await
            .unwrap()
            .services
            .unwrap()
            .is_empty()
    );
    assert!(workspace.cwd.join("closed-V2").exists());
}

const ENDLESS: &str = "export default ({ services, contracts, workspace }) => {
    services.replace(contracts.model, async (_request, signal) => (async function* () {
        try {
            while (!signal.aborted) { yield { type: 'text', delta: '.' }; await Bun.sleep(1); }
        } finally { await Bun.write(workspace + '/ended', String(signal.aborted)); }
    })());
    services.replace(contracts.storage, async request => {
        if (request.sessionId === 'crash') process.exit(3);
        return process.pid;
    });
}";

#[tokio::test]
async fn a_stream_ends_with_its_reader_and_a_module_that_crashed_starts_again() {
    let workspace = Workspace::new();
    let runtime = workspace.runtime();
    platform(&workspace, "endless", "project", ENDLESS).await;
    runtime.prepare_project(&Abort::new()).await.unwrap();
    let ended = workspace.cwd.join("ended");
    for aborts in [false, true] {
        let signal = Abort::new();
        let ask = ServiceCall {
            signal: signal.clone(),
            ..call("harness.model@1", model_input())
        };
        let mut running = stream(&workspace, None, ask, None).await;
        running.next().await.unwrap().unwrap();
        if aborts {
            signal.abort(Error::new(codes::CANCELLED, "Stopped by the user"));
            while let Some(item) = running.next().await {
                if let Err(error) = item {
                    assert_eq!(error.message, "Stopped by the user");
                    break;
                }
            }
        }
        drop(running);
        wait_for("the end of the stream", || ended.exists()).await;
        std::fs::remove_file(&ended).unwrap();
    }

    let read = |session: &str| {
        let request = json!({ "operation": "read", "sessionId": session });
        let call = call("harness.storage@1", request);
        runtime.services(None).invoke(call, None)
    };
    let first = read("a").await.unwrap().into_value().unwrap();
    let error = read("crash").await.err().unwrap();
    assert_eq!(error.code, MODULE_FAILED);
    runtime.prepare_project(&Abort::new()).await.unwrap();
    let second = read("a").await.unwrap().into_value().unwrap();
    assert!(second.is_u64() && first != second);
    runtime.dispose().await;
}

#[tokio::test]
async fn a_chat_cannot_bring_a_journal_and_a_project_cannot_need_a_chat() {
    let workspace = Workspace::new();
    let journal = "export default ({ services, contracts }) =>
        services.replace(contracts.storage, async () => null);";
    platform(&workspace, "journal", "session", journal).await;
    let error = workspace.activate("chat", "journal").await.unwrap_err();
    assert_eq!(
        error.message,
        "Journal storage requires platform.scope project"
    );
    let project = json!({
        "requires": ["journal"], "platform": { "entry": "platform.mjs", "scope": "project" },
    });
    let empty = "export default () => {};";
    workspace
        .add("project", project, &[("platform.mjs", empty)])
        .await;
    let state = workspace.runtime().state(None).await.unwrap();
    assert_eq!(
        state.errors[0].message,
        "Project service cannot depend on session platform journal"
    );
}

#[tokio::test]
async fn a_setup_that_never_ends_is_given_up_and_the_project_opens() {
    let workspace = Workspace::new();
    let code = "export default async ({ workspace }) => {
        await Bun.write(workspace + '/started', 'yes');
        await new Promise(() => {});
    };";
    // Trusting the module already loads the services of the project.
    let trusting = platform(&workspace, "stuck", "project", code);
    let waiting = async {
        wait_for("the setup", || workspace.cwd.join("started").exists()).await;
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(31)).await;
        tokio::time::resume();
    };
    tokio::join!(trusting, waiting);
    let state = workspace.runtime().state(None).await.unwrap();
    assert_eq!(
        state.errors[0].message,
        "The setup of module stuck did not finish in 30 seconds"
    );
    workspace.runtime().dispose().await;
}

#[tokio::test]
async fn an_activation_that_is_stopped_ends_at_once_and_leaves_nothing_loaded() {
    let workspace = Workspace::new();
    let code = "export default async ({ workspace, effect }) => { await effect(async () => {
        await Bun.write(workspace + '/started', 'yes');
        while (!(await Bun.file(workspace + '/release').exists())) await Bun.sleep(5);
        return () => Bun.write(workspace + '/cleaned', 'yes');
    }); };";
    platform(&workspace, "slow", "session", code).await;
    let context = workspace.context("chat");
    let signal = context.signal.clone();
    let tool = workspace.runtime().tool();
    let args = tool
        .refine(json!({ "operation": "activate", "name": "slow" }))
        .unwrap();
    let stop = async {
        wait_for("the setup", || workspace.cwd.join("started").exists()).await;
        signal.cancel();
        write(&workspace.cwd.join("release"), "");
    };
    let (result, ()) = tokio::join!(tool.execute(args, context), stop);
    assert!(result.map_or(true, |result| !result.ok));
    wait_for("the cleanup", || workspace.cwd.join("cleaned").exists()).await;
    assert!(workspace.active("chat").await.is_empty());
}
