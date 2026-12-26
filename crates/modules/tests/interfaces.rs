//! Pages and styles of modules.

use fl_events::module_surface::ModuleSurfaceInput;
use fl_modules::SurfaceTarget;
use fl_ports::ModuleSessionPort;
use fl_proto::modules::{ModuleChange, ModuleFrameRequest};
use serde_json::{Value, json};

use crate::support::Workspace;

const MEASURE: &str = "mcp_module_studio__runtime_measure";

async fn studio(workspace: &Workspace) -> String {
    let surfaces = json!([
        {
            "id": "page", "title": "Page", "entry": "page.html",
            "tools": [MEASURE], "resources": ["guide"],
        },
        {
            "id": "panel", "title": "Panel", "entry": "page.html",
            "placement": { "selector": "#side", "position": "append" },
            "harness": { "state": true, "commands": ["interface.styles"] },
        },
    ]);
    let extras = json!({
        "resources": [{ "id": "guide", "path": "guide.md", "description": "Guide" }],
        "runtime": { "entry": "runtime.mjs" }, "styles": ["theme.css"], "surfaces": surfaces,
    });
    let files = [
        ("page.html", "<h1>Studio</h1>"),
        ("guide.md", "Show visual proof."),
        ("theme.css", "body {}"),
        ("runtime.mjs", "export default () => {}"),
    ];
    workspace.add("studio", extras, &files).await
}

fn request(method: &str, fields: Value) -> ModuleFrameRequest {
    let mut request = json!({ "type": "flecten.module.request", "id": "1", "method": method });
    for (key, value) in fields.as_object().unwrap() {
        request[key] = value.clone();
    }
    ModuleFrameRequest::parse(request).unwrap()
}

async fn choose(workspace: &Workspace, enabled: bool) {
    let path = workspace.folder("studio").to_string_lossy().into_owned();
    workspace
        .modules
        .change(ModuleChange::Interface { path, enabled })
        .await
        .unwrap();
}

#[tokio::test]
async fn a_chosen_interface_is_there_without_a_chat_and_starts_nothing() {
    let workspace = Workspace::new();
    let revision = studio(&workspace).await;
    let runtime = workspace.runtime();
    let target = SurfaceTarget {
        session_id: None,
        module: "studio",
        surface: "panel",
        revision: &revision,
    };
    let error = runtime.surface_html(target).await.unwrap_err();
    assert_eq!(error.message, "Module surface changed. Reopen it.");
    let styles = request(
        "request",
        json!({
            "command": { "type": "interface.styles", "css": "" },
        }),
    );

    choose(&workspace, true).await;
    let state = runtime.state(None).await.unwrap();
    let shown: Vec<&str> = state
        .surfaces
        .iter()
        .map(|surface| surface.id.as_str())
        .collect();
    assert_eq!(shown, ["page", "panel"]);
    assert_eq!(state.interfaces[0].surfaces, ["panel"]);
    assert_eq!(state.interfaces[0].styles, 1);
    assert_eq!(
        runtime.surface_html(target).await.unwrap(),
        "<h1>Studio</h1>"
    );
    assert_eq!(
        runtime.styles("studio", &revision).await.unwrap(),
        ["body {}"]
    );
    runtime
        .authorize(target, &request("snapshot", json!({})))
        .await
        .unwrap();
    runtime.authorize(target, &styles).await.unwrap();
    for (target, method) in [
        (target, "subscribe"),
        (
            SurfaceTarget {
                surface: "page",
                ..target
            },
            "snapshot",
        ),
    ] {
        let error = runtime
            .authorize(target, &request(method, json!({})))
            .await
            .unwrap_err();
        assert_eq!(
            error.message,
            "Harness access is not granted to this surface"
        );
    }
    assert!(workspace.servers.started.lock().unwrap().is_empty());

    workspace.activate("chat", "studio").await.unwrap();
    choose(&workspace, false).await;
    let target = SurfaceTarget {
        session_id: Some("chat"),
        ..target
    };
    let error = runtime.authorize(target, &styles).await.unwrap_err();
    assert!(error.message.starts_with("Select this module interface"));
    let state = runtime.state(Some("chat")).await.unwrap();
    assert_eq!(state.surfaces.len(), 1);
}

#[tokio::test]
async fn a_page_reaches_only_what_its_manifest_grants() {
    let workspace = Workspace::new();
    let revision = studio(&workspace).await;
    let ask = async |surface: &str, revision: &str, request: ModuleFrameRequest| {
        let input = ModuleSurfaceInput {
            name: "studio".into(),
            surface: surface.into(),
            revision: revision.into(),
            request,
        };
        workspace
            .runtime()
            .invoke_surface(input, workspace.context("chat"))
            .await
    };
    let tools = request("tools", json!({}));
    assert!(ask("page", &revision, tools.clone()).await.is_err());
    choose(&workspace, true).await;
    // The first request of a page starts the module of its chat.
    let listed = ask("page", &revision, tools.clone()).await.unwrap();
    assert!(listed.output.contains(MEASURE));
    assert_eq!(workspace.active("chat").await, ["studio"]);
    assert_eq!(
        ask("panel", &revision, tools.clone()).await.unwrap().output,
        "```json\n[]\n```"
    );

    let call = request(
        "call",
        json!({ "tool": MEASURE, "arguments": { "seconds": 2 } }),
    );
    assert_eq!(
        ask("page", &revision, call.clone()).await.unwrap().output,
        "48 frames"
    );
    let read = request("read", json!({ "resource": "guide", "offset": 5 }));
    let page = ask("page", &revision, read.clone()).await.unwrap().output;
    assert!(page.contains("visual proof.") && !page.contains("Show"));
    let error = ask("panel", &revision, call).await.unwrap_err();
    assert_eq!(error.message, "Tool is not granted to this surface");
    let error = ask("panel", &revision, read).await.unwrap_err();
    assert_eq!(error.message, "Resource is not granted to this surface");
    let error = ask("page", "stale", tools).await.unwrap_err();
    assert_eq!(error.message, "Module surface changed. Reopen it.");
}
