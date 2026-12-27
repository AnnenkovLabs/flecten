use std::fs;

use serde_json::{Value, json};

use crate::harness::Harness;

fn page(author: &str) -> String {
    format!(
        "---\ntitle: Notes\nauthor: {author}\ncreated: 2026-01-01T00:00:00.000Z\nupdated: 2026-01-01T00:00:00.000Z\n---\nKeep me.\n"
    )
}

#[tokio::test]
async fn linking_the_persons_page_waits_as_a_proposal() {
    let project = fl_base::testing::temp_dir();
    let file = project.join(".atlas/mine.md");
    fs::create_dir_all(project.join(".atlas")).expect("folder");
    let before = page("user");
    fs::write(&file, &before).expect("page");
    let root = project.to_string_lossy().into_owned();
    let text = before.clone();
    let revision = fl_atlas::revision(&before);
    let harness = Harness::new(move |name, _| match name {
        "atlas.read" => json!({
            "space": "project", "path": "mine.md", "text": text, "revision": revision,
            "backlinks": [], "outdated": [], "proposals": 0,
        }),
        "settings.get" => json!({"settings": {"info": {"cwd": root, "projectRoot": root}}}),
        _ => json!({}),
    });
    let out = harness
        .output("s_1", "atlas_link_chat", json!({"path": "mine.md"}))
        .await;
    assert!(out.contains("proposal"), "{out}");
    assert_eq!(fs::read_to_string(&file).expect("page"), before);
    assert!(harness.sent("atlas.link").is_empty());
}

fn board() -> Value {
    json!({
        "id": "release", "name": "Release", "space": "project", "path": "boards/release",
        "createdAt": "2026-01-01T00:00:00.000Z", "updatedAt": "2026-01-01T00:00:00.000Z",
        "columns": [
            {"id": "review", "title": "Review", "role": "review"},
            {"id": "done", "title": "Done", "role": "done"},
        ],
        "cards": [{
            "id": "c1", "title": "Ship", "status": "review",
            "createdAt": "2026-01-01T00:00:00.000Z", "updatedAt": "2026-01-01T00:00:00.000Z",
        }],
    })
}

#[tokio::test]
async fn changing_columns_never_strands_a_card() {
    let harness = Harness::new(|name, _| match name {
        "atlas.tree" => json!({
            "space": "project", "root": "/x", "exists": true,
            "entries": [{"path": "boards/release", "kind": "board", "title": "Release",
                "type": "page", "author": "user", "updated": "2026-01-01T00:00:00.000Z"}],
        }),
        "atlas.board.get" => board(),
        _ => json!({}),
    });
    let without = json!({"path": "boards/release", "columns": [{"id": "done", "title": "Done"}]});
    let refused = harness.output("s", "atlas_edit_board", without).await;
    assert!(refused.contains("c1 \"Ship\" (review)"), "{refused}");
    assert!(harness.sent("atlas.board.save").is_empty());
    let renamed = json!({"path": "boards/release", "columns": [
        {"id": "review", "title": "Check"}, {"id": "done", "title": "Done"},
    ]});
    harness.output("s", "atlas_edit_board", renamed).await;
    let saved = &harness.sent("atlas.board.save")[0]["board"];
    assert_eq!(saved["name"], "Release");
    assert_eq!(saved["columns"][0]["role"], "review");
}

#[tokio::test]
async fn a_deleted_page_is_found_in_the_trash_and_comes_back() {
    let harness = Harness::new(|name, args| match name {
        "atlas.trash.list" if args["space"] == "personal" => json!({ "items": [{
            "id": "t1", "kind": "page", "title": "Plan", "path": "plan.md", "originalPath": "plan.md",
            "deletedAt": "2026-01-01T00:00:00.000Z",
        }] }),
        "atlas.trash.list" => json!({ "items": [] }),
        "atlas.trash.restore" => json!({ "path": "plan.md" }),
        _ => json!({}),
    });
    let listed = harness.output("s", "atlas_list_trash", json!({})).await;
    assert!(
        listed.contains("- id: t1, space: personal, page \"Plan\", path: plan.md"),
        "{listed}"
    );
    let back = harness
        .output("s", "atlas_restore", json!({ "id": "t1" }))
        .await;
    assert_eq!(back, "Restored to plan.md in the personal space.");
    assert_eq!(harness.sent("atlas.trash.restore")[0]["space"], "personal");
    let gone = harness
        .output("s", "atlas_restore", json!({ "id": "t2" }))
        .await;
    assert!(gone.contains("atlas_list_trash"), "{gone}");
}
