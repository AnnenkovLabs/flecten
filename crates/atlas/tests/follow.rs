use std::fs;

use fl_atlas::{Atlas, CardInput, atlas_code};
use fl_base::{Abort, testing};
use fl_proto_services::atlas::{AtlasBoardMeta, AtlasCard};
use serde_json::json;

fn open(cwd: &std::path::Path) -> Atlas {
    Atlas::with_profile(cwd, Some(cwd), cwd.join("profile")).unwrap()
}

#[tokio::test]
async fn links_cards_and_milestones_follow_a_page() {
    let dir = testing::temp_dir();
    let atlas = open(&dir);
    let space = atlas.space(None).unwrap();
    let signal = Abort::new();
    let write = |path: &'static str, text: &'static str| space.write(path, text, None, &signal);
    write("auth.md", "![a](pics/a.png) [me](auth.md) [up](../out.md)")
        .await
        .unwrap();
    write(
        "notes.md",
        "[[AUTH|sign in]] [[auth#Keys]] `[[auth]]`\n\n```\n[[auth]]\n```\n[doc](auth.md#top)",
    )
    .await
    .unwrap();
    fs::write(dir.join("out.md"), "out").unwrap();
    fs::create_dir_all(space.root().join("pics")).unwrap();
    fs::write(space.root().join("pics/a.png"), "png").unwrap();
    fs::write(
        space.root().join("map.canvas"),
        r#"{"nodes":[{"id":"n","type":"file","file":"auth.md","x":0,"y":0,"width":1,"height":1,"extra":1}],"edges":[]}"#,
    )
    .unwrap();
    space
        .move_to("auth.md", "specs/login.md", &signal)
        .await
        .unwrap();
    let read = |path: &str| fs::read_to_string(space.root().join(path)).unwrap();
    assert!(
        read("notes.md").ends_with(
            "[[specs/login|sign in]] [[specs/login#Keys]] `[[auth]]`\n\n```\n[[auth]]\n```\n[doc](specs/login.md#top)"
        ),
        "{}",
        read("notes.md")
    );
    assert!(
        read("specs/login.md").ends_with("![a](../pics/a.png) [me](login.md) [up](../../out.md)"),
        "{}",
        read("specs/login.md")
    );
    let canvas = read("map.canvas");
    assert!(canvas.contains("specs/login.md") && canvas.contains("\"extra\": 1"));

    let milestone = "---\ntitle: Alpha\ntype: milestone\n---\n";
    let revision = write("alpha.md", milestone).await.unwrap();
    write("plan.md", "---\nmilestone: Alpha\n---\n")
        .await
        .unwrap();
    let meta = AtlasBoardMeta::parse(json!({"id": "w", "name": "W",
        "columns": [{"id": "open", "title": "Open"}], "createdAt": "x", "updatedAt": "x"}))
    .unwrap();
    let first = space
        .save_board("boards/w", meta.clone(), &signal)
        .await
        .unwrap();
    let now = "2026-12-19T10:00:00.000Z";
    let card = AtlasCard::parse(json!({"id": "c", "title": "C", "status": "open",
        "milestone": "Alpha", "createdAt": now, "updatedAt": now}))
    .unwrap();
    space
        .card("boards/w", CardInput::Whole(Box::new(card)), None, &signal)
        .await
        .unwrap();
    let file = space.root().join("boards/w/cards/c.md");
    let text = read("boards/w/cards/c.md").replace("---\n", "---\nestimate: 3\n");
    fs::write(&file, text.replacen("status: open", "status: nope", 1)).unwrap();
    fs::write(space.root().join("boards/w/cards/bad.md"), "---\n<<<<").unwrap();

    let renamed = milestone.replace("Alpha", "Beta");
    space
        .write("alpha.md", &renamed, Some(&revision), &signal)
        .await
        .unwrap();
    assert!(read("plan.md").contains("milestone: Beta"));
    let board = space.board("boards/w", &signal).await.unwrap();
    assert_eq!(board.damaged, ["bad.md"]);
    assert_eq!(board.cards[0].status, "open");
    assert_eq!(board.cards[0].milestone.as_deref(), Some("Beta"));
    assert!(read("boards/w/cards/c.md").contains("estimate: 3"));

    let stale = AtlasBoardMeta {
        revision: Some(first),
        ..meta
    };
    fs::write(
        space.root().join("boards/w/board.json"),
        read("boards/w/board.json").replace("\"W\"", "\"V\""),
    )
    .unwrap();
    let refused = space.save_board("boards/w", stale, &signal).await;
    assert_eq!(atlas_code(&refused.unwrap_err()), Some("conflict"));
}

#[tokio::test]
async fn text_in_another_encoding_is_not_rewritten() {
    let dir = testing::temp_dir();
    let atlas = open(&dir);
    let space = atlas.space(None).unwrap();
    let signal = Abort::new();
    space.write("a.md", "A", None, &signal).await.unwrap();
    let old = b"\xcf\xf0 [[a]]".to_vec();
    fs::write(space.root().join("old.md"), &old).unwrap();
    assert!(space.read("old.md", &signal).await.is_err());
    assert!(space.link("old.md", "s", &signal).await.is_err());
    space.move_to("a.md", "b.md", &signal).await.unwrap();
    assert_eq!(fs::read(space.root().join("old.md")).unwrap(), old);

    fs::write(
        space.root().join("bom.md"),
        "\u{feff}---\ntitle: Marked\n---\n",
    )
    .unwrap();
    let catalog = space.catalog(&signal).await.unwrap();
    assert!(catalog.entries.iter().any(|entry| entry.title == "Marked"));
}
