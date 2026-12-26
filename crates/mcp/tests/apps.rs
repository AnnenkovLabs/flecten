//! Widgets, and the servers as the settings window shows them.

use std::path::Path;

use fl_base::testing::temp_dir;
use fl_mcp::{
    McpServers, McpSessionRuntime, McpSignIn, McpViewInput, call_mcp_app_tool, mcp_server_views,
    read_app_copy, read_mcp_app, read_mcp_resource, remove_app_copies, save_app_copy,
};
use fl_proto::mcp::{McpProblem, McpProblemKind, McpServerView};
use serde_json::{Value, json};

use crate::support::{Server, connect, initialized, object, plain_tool, servers, tool_names};

const ICON: &str = "data:image/png;base64,iVBORw0KGgo=";
const PAGE: &str = "ui://board/main";

async fn board() -> Server {
    Server::new(|got| {
        let params = &got.message()["params"];
        Some(match got.method().as_str() {
            "initialize" => {
                let about = json!({"name": "board", "title": "Board", "version": "1", "icons": [{"src": ICON}]});
                got.reply(initialized(json!({"tools": {}, "resources": {}}), about))
            }
            "tools/list" => {
                let mut show = plain_tool("show");
                show["_meta"] = json!({"ui/resourceUri": PAGE});
                let mut refresh = plain_tool("refresh");
                refresh["_meta"] = json!({"ui": {"visibility": ["app"]}});
                refresh["annotations"] = json!({"readOnlyHint": true});
                let mut model = plain_tool("think");
                model["_meta"] = json!({"ui": {"visibility": ["model"]}});
                got.reply(json!({"tools": [show, refresh, model]}))
            }
            "tools/call" => got.reply(json!({"content": [], "structuredContent": {"seen": params["name"]}})),
            "resources/list" => got.reply(json!({"resources": [
                {"uri": PAGE, "name": "Main", "_meta": {"ui": {"prefersBorder": true}}}
            ]})),
            "resources/templates/list" => got.reply(json!({"resourceTemplates": []})),
            "resources/read" => {
                let kind = if params["uri"] == PAGE { "text/html;profile=mcp-app" } else { "text/html" };
                got.reply(json!({"contents": [{"uri": params["uri"], "mimeType": kind, "text": "<b>hi</b>"}]}))
            }
            _ => return None,
        })
    })
    .await
}

fn view(
    saved: &McpServers,
    runtime: &McpSessionRuntime,
    signed: Option<McpSignIn>,
) -> Vec<McpServerView> {
    let rules = [json!({"action": "mcp", "tool": "mcp_board_show", "policy": "allow"})]
        .map(|rule| serde_json::from_value(rule).unwrap());
    mcp_server_views(McpViewInput {
        servers: saved,
        runtime: Some(runtime),
        modules: &[],
        rules: &rules,
        free: &|tool| tool == "mcp_board_think",
        authorization: &|_| signed.clone(),
    })
}

#[tokio::test]
async fn the_view_lists_every_tool_and_hides_secrets() {
    let server = board().await;
    let saved = servers([
        (
            "board",
            json!({"url": format!("{}?key=hidden-value", server.url())}),
        ),
        (
            "off",
            json!({"command": "bun", "enabled": false, "name": "Later"}),
        ),
        ("wrong", json!({"url": "file:///tmp/socket"})),
    ]);
    let runtime = connect(Path::new("."), saved.clone()).await;
    let model = [
        "mcp_board_show",
        "mcp_board_think",
        "mcp_board_read_resource",
    ];
    assert_eq!(tool_names(&runtime), model);

    let signed = McpSignIn {
        signed_in: true,
        problem: None,
    };
    let views = serde_json::to_value(view(&saved, &runtime, Some(signed))).unwrap();
    let board = &views[0];
    for (field, value) in [
        ("name", json!("Board")),
        ("icon", json!(ICON)),
        ("target", json!(format!("{}?key=…", server.url()))),
        ("state", json!("ready")),
        ("signedIn", json!(true)),
    ] {
        assert_eq!(board[field], value, "{field}");
    }
    let tools: Vec<Value> = board["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| {
            json!([
                tool["id"],
                tool["access"],
                tool["app"],
                tool["appOnly"],
                tool["free"],
                tool["readOnly"]
            ])
        })
        .collect();
    assert_eq!(
        tools,
        [
            json!(["mcp_board_refresh", "default", null, true, null, true]),
            json!(["mcp_board_show", "allow", PAGE, null, null, null]),
            json!(["mcp_board_think", "default", null, null, true, null]),
        ]
    );
    assert_eq!(
        (&views[1]["name"], &views[1]["state"]),
        (&json!("Later"), &json!("closed"))
    );
    assert_eq!(
        (&views[1]["enabled"], &views[1]["tools"]),
        (&json!(false), &json!([]))
    );
    assert_eq!(views[2]["problem"]["kind"], "invalid_config");

    // A connection that works has no problem, whatever an earlier sign-in ended with.
    let problem = McpProblem {
        kind: McpProblemKind::Unreachable,
        detail: "x".into(),
        command: None,
        status: None,
    };
    let failed = McpSignIn {
        signed_in: false,
        problem: Some(problem),
    };
    assert_eq!(view(&saved, &runtime, Some(failed))[0].problem, None);
    runtime.close().await;
}

#[tokio::test]
async fn a_widget_reads_its_page_and_calls_only_its_own_tools() {
    let server = board().await;
    let saved = |more: Value| {
        let mut config = object(json!({"url": server.url()}));
        config.extend(object(more));
        servers([("board", config.into())])
    };
    let runtime = connect(Path::new("."), saved(json!({}))).await;
    let connection = runtime.connections().remove(0);
    let page = read_mcp_app(&connection, PAGE).await.unwrap();
    assert_eq!(
        (page.html.as_str(), page.prefers_border, page.saved),
        ("<b>hi</b>", Some(true), false)
    );
    let reads = || {
        server
            .got()
            .iter()
            .filter(|got| got.method() == "resources/read")
            .count()
    };
    let before = reads();
    assert_eq!(read_mcp_app(&connection, PAGE).await.unwrap(), page);
    assert_eq!(reads(), before);
    assert!(read_mcp_app(&connection, "ui://board/plain").await.is_err());
    assert!(
        read_mcp_app(&connection, "https://example.com")
            .await
            .is_err()
    );
    let raw = read_mcp_resource(&connection, PAGE).await.unwrap();
    assert_eq!(raw["contents"][0]["text"], "<b>hi</b>");

    let result = call_mcp_app_tool(&connection, "refresh", json!({}))
        .await
        .unwrap();
    assert_eq!(result["structuredContent"]["seen"], "refresh");
    for wrong in ["think", "absent"] {
        assert!(
            call_mcp_app_tool(&connection, wrong, json!({}))
                .await
                .is_err(),
            "{wrong}"
        );
    }
    assert!(
        call_mcp_app_tool(&connection, "refresh", json!([]))
            .await
            .is_err()
    );

    runtime.apply(saved(json!({"readOnly": true})), true).await;
    let blocked = call_mcp_app_tool(&connection, "refresh", json!({}))
        .await
        .unwrap_err();
    assert!(blocked.message.contains("read-only"));
    runtime.close().await;
}

#[tokio::test]
async fn a_kept_page_opens_without_the_server() {
    let dir = temp_dir();
    let app: fl_proto::mcp::McpApp =
        serde_json::from_value(json!({"html": "<b>hi</b>", "saved": false})).unwrap();
    save_app_copy(&dir, "a", PAGE, app.clone()).await.unwrap();
    save_app_copy(&dir, "b", PAGE, app).await.unwrap();
    assert_eq!(
        read_app_copy(&dir, "a", PAGE).await.unwrap().html,
        "<b>hi</b>"
    );
    assert!(read_app_copy(&dir, "a", "ui://other").await.is_none());
    remove_app_copies(&dir, "a").await.unwrap();
    assert!(read_app_copy(&dir, "a", PAGE).await.is_none());
    assert!(read_app_copy(&dir, "b", PAGE).await.is_some());
}
