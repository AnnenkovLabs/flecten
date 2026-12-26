use fl_base::testing::temp_dir;
use fl_config::parse_mcp_server_config;
use fl_mcp::McpSecureStore;
use fl_mcp_host::{McpAppContexts, McpSecrets, edit_server};
use fl_proto::mcp::McpEdit;
use serde_json::json;

#[test]
fn a_widget_keeps_its_last_text_until_it_is_taken() {
    let contexts = McpAppContexts::default();
    contexts.set("s", "call", "board", "first");
    contexts.set("s", "call", "board", "selected card 7");
    let taken = contexts.take("s");
    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0].label, "Widget of board");
    assert!(taken[0].text.ends_with("\n\nselected card 7"));
    assert!(contexts.take("s").is_empty());
    for n in 0..10 {
        contexts.set("s", &n.to_string(), "board", "x");
    }
    assert_eq!(contexts.take("s").len(), 8);
}

#[tokio::test]
async fn one_sign_in_covers_every_folder_and_a_sign_out_hides_older_ones() {
    let root = temp_dir();
    let (home, first, second) = (
        root.join("").join("home"),
        root.join("").join("a"),
        root.join("").join("b"),
    );
    let url = "https://mcp.example.com";
    // As saved per folder before sign-ins moved to the profile.
    let older = McpSecrets::at(first.clone(), &first, &first.to_string_lossy(), url);
    let store = McpSecrets::at(home.clone(), &first, "docs", url);
    let other = McpSecrets::at(home, &second, "docs", url);
    store
        .set(vec![("issuer".into(), "one".into())])
        .await
        .expect("saved");
    assert_eq!(
        other.get("issuer").await.expect("read").as_deref(),
        Some("one")
    );
    store.delete("issuer").await.expect("deleted");
    store.signed_out().await.expect("marked");
    older
        .set(vec![("issuer".into(), "old".into())])
        .await
        .expect("saved");
    assert_eq!(store.get("issuer").await.expect("read"), None);
}

#[test]
fn a_new_address_does_not_receive_the_old_keys() {
    let saved = parse_mcp_server_config(json!({
        "url": "https://a.example/mcp",
        "headers": { "Authorization": "Bearer k", "X-Plain": "p" },
        "secrets": ["Authorization"],
        "oauth": { "clientId": "id", "clientSecret": "s", "scopes": [] },
    }))
    .expect("server");
    let edit = |value: serde_json::Value| McpEdit::parse(value).expect("edit");
    let moved =
        edit_server(&saved, &edit(json!({ "url": "https://b.example/mcp" }))).expect("moved");
    let moved = serde_json::to_value(moved).expect("json");
    assert_eq!(moved["headers"], json!({ "X-Plain": "p" }));
    assert_eq!(moved["oauth"], json!({ "clientId": "id", "scopes": [] }));
    assert!(moved.get("secrets").is_none());
    let renamed = edit_server(
        &saved,
        &edit(json!({ "values": { "authorization": "Bearer n", "x-plain": null } })),
    )
    .expect("edited");
    let renamed = serde_json::to_value(renamed).expect("json");
    assert_eq!(renamed["headers"], json!({ "authorization": "Bearer n" }));
    assert_eq!(renamed["secrets"], json!(["authorization"]));
    let orphan = edit_server(
        &saved,
        &edit(json!({ "clientId": "", "clientSecret": "z" })),
    );
    assert_eq!(
        orphan.expect_err("no id").message,
        "A client secret needs a client id."
    );
}
