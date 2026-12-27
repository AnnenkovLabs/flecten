use std::fs;

use fl_atlas::{Atlas, WriteResult, atlas_code};
use fl_base::{Abort, testing};
use fl_ports::AtlasAccess;
use serde_json::json;

fn open(cwd: &std::path::Path) -> Atlas {
    Atlas::with_profile(cwd, Some(cwd), cwd.join("profile")).unwrap()
}

#[tokio::test]
async fn an_agent_writes_only_over_what_it_has_read() {
    let dir = testing::temp_dir();
    let atlas = open(&dir);
    let space = atlas.space(None).unwrap();
    let signal = Abort::new();
    let agent = |text: &'static str| space.agent_write("plan.md", text, "s", "plan", &signal);
    agent("One.").await.unwrap();
    // Its own write is what it saw last.
    agent("Two.").await.unwrap();

    let file = space.root().join("plan.md");
    let edited = fs::read_to_string(&file).unwrap() + "\nThe person's paragraph.";
    fs::write(&file, &edited).unwrap();
    let refused = agent("Three.").await.unwrap_err();
    assert_eq!(atlas_code(&refused), Some("conflict"));
    assert!(refused.to_string().contains("Read it"), "{refused}");
    assert_eq!(fs::read_to_string(&file).unwrap(), edited);

    let read = json!({"operation": "read", "path": "plan.md"});
    atlas.execute(read, "s", signal.clone()).await.unwrap();
    assert!(agent("Three.").await.is_ok());
}

#[tokio::test]
async fn a_canvas_of_the_person_is_not_overwritten() {
    let dir = testing::temp_dir();
    let atlas = open(&dir);
    let space = atlas.space(None).unwrap();
    let signal = Abort::new();
    let empty = r#"{"nodes":[],"edges":[]}"#;
    let agent = || space.agent_write("map.canvas", empty, "s", "map", &signal);
    assert!(matches!(agent().await.unwrap(), WriteResult::Saved { .. }));
    assert!(matches!(agent().await.unwrap(), WriteResult::Saved { .. }));

    // The person remakes it: from now on it is theirs.
    let file = space.root().join("map.canvas");
    let shown = space.read("map.canvas", &signal).await.unwrap().revision;
    let card = r#"{"nodes":[{"id":"n","type":"text","text":"Mine","x":0,"y":0,"width":1,"height":1}],"edges":[]}"#;
    space
        .write("map.canvas", card, Some(&shown), &signal)
        .await
        .unwrap();
    let kept = fs::read_to_string(&file).unwrap();
    let read = json!({"operation": "read", "path": "map.canvas"});
    atlas.execute(read, "s", signal.clone()).await.unwrap();
    assert!(matches!(agent().await.unwrap(), WriteResult::Proposed(_)));
    assert_eq!(fs::read_to_string(&file).unwrap(), kept);
}
