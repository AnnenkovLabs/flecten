//! Cards in an answer: what may stand on them and what a wrong call costs.

use serde_json::{Value, json};

use crate::harness::Harness;

fn catalog(entries: Value) -> Harness {
    Harness::new(move |_, _| {
        json!({
            "moduleMarketplace": { "sources": [], "entries": entries, "errors": [] },
            "moduleState": { "revision": 0, "modules": [], "active": [], "surfaces": [], "errors": [] },
        })
    })
}

#[tokio::test]
async fn only_a_module_that_the_catalog_lists_becomes_a_card() {
    let empty = catalog(json!([]));
    let nothing = empty
        .output("s_1", "module_search", json!({ "query": "board" }))
        .await;
    assert!(
        nothing.contains("The bundled catalog is empty"),
        "{nothing}"
    );
    assert!(nothing.contains("Catalog sources"), "{nothing}");

    let harness = catalog(json!([{
        "source": "bundled", "name": "kanban-sync", "title": "Kanban sync", "publisher": "Acme",
        "category": "workflow", "description": "Keeps the board in step with issues.",
        "version": "1.0.0", "revision": "a".repeat(64), "requires": [], "capabilities": [],
        "native": false, "interface": false,
    }]));
    let found = harness
        .output("s_1", "module_search", json!({ "query": "board issues" }))
        .await;
    assert!(found.contains("id: kanban-sync"), "{found}");
    let suggest = |id: &str| json!({ "modules": [id], "reason": "Fits." });
    let shown = harness
        .run("s_1", "module_suggest", suggest("kanban-sync"))
        .await
        .0;
    let data = shown.expect("a card").data.expect("data");
    assert_eq!(data["kind"], "module_cards");
    assert_eq!(data["modules"][0]["name"], "kanban-sync");
    let unknown = harness
        .run("s_1", "module_suggest", suggest("nope"))
        .await
        .0;
    assert!(
        unknown
            .expect_err("refused")
            .message
            .contains("module_search")
    );
}

#[cfg(unix)]
#[tokio::test]
async fn files_of_the_project_are_sent_and_nothing_else() {
    let harness = catalog(json!([]));
    let outside = fl_base::testing::temp_dir();
    std::fs::write(harness.folder.join("report.md"), "done").expect("a file");
    std::fs::write(outside.join("private.txt"), "secret").expect("a file");
    let private = outside.join("private.txt");
    std::os::unix::fs::symlink(&private, harness.folder.join("link.txt")).expect("a link");
    let sent = harness
        .run("s_1", "send_file", json!({ "paths": ["report.md"] }))
        .await
        .0;
    let data = sent.expect("a card").data.expect("data");
    let file = &data["files"][0];
    let shown = (
        &data["kind"],
        &file["shown"],
        &file["bytes"],
        &file["outside"],
    );
    assert_eq!(
        shown,
        (
            &json!("file_cards"),
            &json!("report.md"),
            &json!(4),
            &json!(false)
        )
    );
    for path in [
        private.to_str().expect("a path"),
        "link.txt",
        "missing.md",
        ".",
    ] {
        // One file that may not be sent keeps the others back too.
        let args = json!({ "paths": ["report.md", path] });
        assert!(
            harness.run("s_1", "send_file", args).await.0.is_err(),
            "{path}"
        );
    }
}

#[tokio::test]
async fn a_suggested_chat_has_an_id_of_its_own_and_starts_nothing() {
    let harness = catalog(json!([]));
    let args = json!({ "title": "Fix flake", "brief": "Fix the flaky test." });
    let card = harness
        .run("s_1", "suggest_new_chat", args)
        .await
        .0
        .expect("a card");
    let data = card.data.expect("data");
    assert_eq!(data["kind"], "chat_card");
    assert!(
        data["chatId"]
            .as_str()
            .is_some_and(|id| id.starts_with("s_") && id.len() > 20)
    );
    assert!(harness.sent("run").is_empty());
}
