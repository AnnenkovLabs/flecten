use std::fs;
use std::path::Path;

use fl_atlas::{AgentCard, Atlas, CardInput, WriteResult, atlas_code};
use fl_base::{Abort, testing};
use fl_ports::AtlasAccess;
use fl_proto_services::atlas::{AtlasBoardMeta, LocalAtlasSpace};
use serde_json::json;

fn open(cwd: &Path) -> Atlas {
    Atlas::with_profile(cwd, Some(cwd), cwd.join("profile")).unwrap()
}

fn text(root: &Path, path: &str) -> String {
    fs::read_to_string(root.join(path)).unwrap()
}

#[tokio::test]
async fn keeps_bytes_and_guards_revisions_and_proposals() {
    let dir = testing::temp_dir();
    let atlas = open(&dir);
    let space = atlas.space(None).unwrap();
    let signal = Abort::new();
    let unknown = "owner:   'A: B'  # keep\r\nextra:\r\n  nested: [a, b]\r\n";
    let body = "Use [[Sessions]].  \r\n\r\nLast line";
    let source = format!("---\r\ntitle: Auth\r\n{unknown}tags:\r\n  - auth\r\n---\r\n{body}");
    let path = "specs/auth.md";
    let created = space.write(path, &source, None, &signal).await.unwrap();
    space.link(path, "s_test", &signal).await.unwrap();
    let page = space.read(path, &signal).await.unwrap();
    assert!(
        page.text.contains(unknown) && page.text.ends_with(body),
        "{}",
        page.text
    );
    assert!(
        page.text.contains("sessions: [s_test]\r\n"),
        "{}",
        page.text
    );

    let stale = space
        .write(path, &source, Some(&created), &signal)
        .await
        .unwrap_err();
    assert_eq!(atlas_code(&stale), Some("conflict"));
    let escape = space.read("../escape.md", &signal).await.unwrap_err();
    assert_eq!(atlas_code(&escape), Some("invalid_path"));

    let change = page.text.replace(body, "Use a short session.");
    let read = json!({"operation": "read", "path": path});
    atlas.execute(read, "s_test", signal.clone()).await.unwrap();
    let args = json!({"operation": "write", "path": path, "text": change, "summary": "Shorten"});
    let told = atlas.execute(args, "s_test", signal.clone()).await.unwrap();
    assert!(told.starts_with("The user will review proposal "), "{told}");
    assert_eq!(
        space.read(path, &signal).await.unwrap().revision,
        page.revision
    );
    let pending = atlas
        .proposals()
        .list(None, Some(path), &signal)
        .await
        .unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(
        pending[0].base_revision.as_deref(),
        Some(page.revision.as_str())
    );
    let accepted = atlas.accept(&pending[0].id, None, &signal).await.unwrap();
    let updated = space.read(path, &signal).await.unwrap();
    assert_eq!(accepted, updated.revision);
    assert!(updated.text.ends_with("Use a short session."));
    assert!(
        atlas
            .proposals()
            .list(None, None, &signal)
            .await
            .unwrap()
            .is_empty()
    );
}

fn board() -> serde_json::Value {
    let now = "2026-12-19T10:00:00.000Z";
    json!({"id": "work", "name": "Work", "columns": [{"id": "open", "title": "Open"}],
        "createdAt": now, "updatedAt": now})
}

#[tokio::test]
async fn an_agent_card_update_keeps_omitted_fields() {
    let dir = testing::temp_dir();
    let atlas = open(&dir);
    let space = atlas.space(None).unwrap();
    let signal = Abort::new();
    let meta = AtlasBoardMeta::parse(board()).unwrap();
    space
        .save_board("boards/work", meta, &signal)
        .await
        .unwrap();
    let card = |value: serde_json::Value| {
        let card: AgentCard = serde_json::from_value(value).unwrap();
        space.card("boards/work", CardInput::Partial(card), Some("s"), &signal)
    };
    let missing = card(json!({"id": "a"})).await.unwrap_err();
    assert!(
        missing.to_string().contains("title and status"),
        "{missing}"
    );
    let lost = card(json!({"id": "a", "title": "A", "status": "doing"}))
        .await
        .unwrap_err();
    assert!(lost.to_string().contains("open (Open)"), "{lost}");

    let description = "d".repeat(600);
    card(
        json!({"id": "a", "title": "A", "status": "open", "description": description,
        "priority": "high", "milestone": "m1"}),
    )
    .await
    .unwrap();
    card(json!({"id": "a", "title": "B"})).await.unwrap();
    let saved = space
        .board("boards/work", &signal)
        .await
        .unwrap()
        .cards
        .remove(0);
    assert_eq!((saved.title.as_str(), saved.status.as_str()), ("B", "open"));
    assert_eq!(saved.description, description);
    assert_eq!(saved.milestone.as_deref(), Some("m1"));
    let file = text(space.root(), "boards/work/cards/a.md");
    assert!(file.starts_with("---\nsessionId: s\ntitle: B\n") || file.contains("\ntitle: B\n"));
    assert!(file.contains("attachments: \n  []\n"), "{file}");

    let args = json!({"operation": "read", "path": "boards/work"});
    let listed = atlas.execute(args, "s", signal.clone()).await.unwrap();
    assert!(listed.contains("milestone: m1"));
    assert!(listed.contains(&format!("  {}", "d".repeat(500))));
    assert!(!listed.contains(&"d".repeat(501)));
}

#[tokio::test]
async fn imports_kanban_boards_once() {
    let dir = testing::temp_dir();
    let atlas = open(&dir);
    let mut legacy = board();
    legacy["scope"] = json!({"kind": "project", "path": &*dir});
    let now = "2026-12-19T10:00:00.000Z";
    legacy["cards"] = json!([{"id": "t", "title": "T", "columnId": "open", "prompt": "Do",
        "createdAt": now, "updatedAt": now}]);
    let state = json!({"version": 1, "boards": [legacy]});
    let signal = Abort::new();
    let imported = atlas.import_kanban(state.clone(), &signal).await.unwrap();
    assert_eq!(imported.len(), 1);
    assert_eq!(imported[0].space, LocalAtlasSpace::Project);
    let space = atlas.space(None).unwrap();
    let cards = space.board("boards/work", &signal).await.unwrap().cards;
    assert_eq!(
        (cards[0].status.as_str(), cards[0].description.as_str()),
        ("open", "Do")
    );
    assert!(
        atlas
            .import_kanban(state, &signal)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn one_damaged_file_never_hides_the_rest_and_links_follow_names() {
    let dir = testing::temp_dir();
    let atlas = open(&dir);
    let space = atlas.space(None).unwrap();
    let root = space.root().to_owned();
    let signal = Abort::new();
    fs::create_dir_all(root.join("boards/broken")).unwrap();
    for (path, content) in [
        ("plain.md", "No header, see [[good]]."),
        ("good.md", "---\ntitle: Good\n---\nText"),
        (
            "wrong.md",
            "---\ntitle: Wrong\ntype: essay\n---\nSee [[good]].",
        ),
        ("yaml.md", "---\ntitle: [oops\n---\nText"),
        ("empty.canvas", ""),
        #[cfg(unix)]
        ("odd\\name.md", "x"),
        ("boards/broken/board.json", "{"),
    ] {
        fs::write(root.join(path), content).unwrap();
    }
    let catalog = space.catalog(&signal).await.unwrap();
    let mut entries: Vec<_> = catalog
        .entries
        .iter()
        .map(|e| (e.path.as_str(), e.kind.as_str(), e.title.as_str()))
        .collect();
    entries.sort_unstable();
    assert_eq!(
        entries,
        [
            ("boards", "folder", "boards"),
            ("boards/broken", "board", "broken"),
            ("empty.canvas", "canvas", "empty"),
            ("good.md", "page", "Good"),
            ("plain.md", "page", "plain"),
            ("wrong.md", "page", "Wrong"),
            ("yaml.md", "page", "yaml"),
        ]
    );
    let plain = catalog
        .entries
        .iter()
        .find(|e| e.path == "plain.md")
        .unwrap();
    assert_eq!(plain.excerpt.as_deref(), Some("No header, see good."));

    space.move_to("good.md", "moved.md", &signal).await.unwrap();
    assert!(text(&root, "plain.md").ends_with("No header, see [[moved]]."));
    space
        .write("linked.md", "See [[Good]].", None, &signal)
        .await
        .unwrap();
    let page = space.read("moved.md", &signal).await.unwrap();
    let renamed = page.text.replace("title: Good", "title: Better");
    space
        .write("moved.md", &renamed, Some(&page.revision), &signal)
        .await
        .unwrap();
    assert!(text(&root, "linked.md").ends_with("See [[moved]]."));
    assert_eq!(
        space
            .read("moved.md", &signal)
            .await
            .unwrap()
            .backlinks
            .len(),
        2
    );
    let hits = atlas.search("see", None, None, &signal).await.unwrap();
    assert!(
        hits.iter()
            .any(|hit| hit.path == "linked.md" && hit.line == 1)
    );
}

#[tokio::test]
async fn trash_keeps_subpages_and_restores_beside_a_replacement() {
    let dir = testing::temp_dir();
    let atlas = open(&dir);
    let space = atlas.space(None).unwrap();
    let signal = Abort::new();
    space
        .write("a.md", "---\ntitle: Parent\n---\nText", None, &signal)
        .await
        .unwrap();
    space
        .write("a/b.md", "Subpage", None, &signal)
        .await
        .unwrap();
    space.write("c.md", "[[a/b]]", None, &signal).await.unwrap();
    space.move_to("a.md", "d.md", &signal).await.unwrap();
    assert!(
        space
            .read("c.md", &signal)
            .await
            .unwrap()
            .text
            .ends_with("[[d/b]]")
    );

    let id = space.trash("d.md", &signal).await.unwrap();
    assert_eq!(space.catalog(&signal).await.unwrap().entries.len(), 1);
    let listed = space.trash_list(&signal).await.unwrap();
    assert_eq!(
        (listed[0].id.as_str(), listed[0].title.as_str()),
        (id.as_str(), "Parent")
    );

    let saved = space
        .agent_write("d.md", "Replacement", "s", "x", &signal)
        .await
        .unwrap();
    assert!(matches!(saved, WriteResult::Saved { .. }));
    assert_eq!(space.restore(&id, &signal).await.unwrap(), "d 2.md");
    assert!(space.root().join("d 2/b.md").exists());
    assert!(space.trash_list(&signal).await.unwrap().is_empty());
}

/// The watch of the system is off here, as it is when there are too many of them.
#[tokio::test]
async fn pages_changed_outside_are_seen_without_a_watch() {
    let dir = testing::temp_dir();
    let atlas = open(&dir);
    let space = atlas.space(None).unwrap();
    let signal = Abort::new();
    space.write("a.md", "# A\n", None, &signal).await.unwrap();
    assert!(space.read("a.md", &signal).await.is_ok());
    let before = space.catalog(&signal).await.unwrap();
    fs::rename(space.root().join("a.md"), space.root().join("b.md")).unwrap();
    let after = space.catalog(&signal).await.unwrap();
    assert!(!std::sync::Arc::ptr_eq(&before, &after));
    assert!(space.read("b.md", &signal).await.is_ok());
}
