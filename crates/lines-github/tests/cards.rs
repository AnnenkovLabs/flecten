//! Cards of the Atlas that are linked to a pull request.

use fl_atlas::CardInput;
use fl_base::Abort;
use fl_proto_services::atlas::LocalAtlasSpace;
use serde_json::{Value, json};

use crate::fake::REPO;
use crate::flows::{path, quiet, world};

#[tokio::test]
async fn a_merge_moves_the_card_to_the_done_column_and_a_close_only_says_so() {
    let world = world(Vec::new()).await;
    quiet(&world.fake);
    let space = world
        .stage
        .home
        .options
        .atlas
        .space(Some(LocalAtlasSpace::Personal))
        .unwrap();
    let signal = Abort::new();
    let now = "2026-01-02T03:04:05.000Z";
    let board = json!({ "id": "work", "name": "Work", "createdAt": now, "updatedAt": now, "columns": [
        { "id": "todo", "title": "To do", "role": "backlog" },
        { "id": "shipped", "title": "Shipped", "role": "done" },
    ] });
    let board = serde_json::from_value(board).unwrap();
    space
        .save_board("boards/work", board, &signal)
        .await
        .unwrap();
    for (id, number, merged_at) in [("merged", 5, json!(now)), ("closed", 6, Value::Null)] {
        let link = json!({ "repo": REPO, "number": number, "state": "open",
            "url": format!("https://github.test/{REPO}/pull/{number}") });
        let card = json!({ "id": id, "title": "Fix it", "status": "todo", "description": "Text",
            "pullRequest": link, "createdAt": now, "updatedAt": now });
        let card = CardInput::Whole(Box::new(serde_json::from_value(card).unwrap()));
        space
            .card("boards/work", card, None, &signal)
            .await
            .unwrap();
        let pull = json!({ "number": number, "title": "Fix it", "state": "closed",
            "html_url": "https://github.test/pull", "merged_at": merged_at,
            "head": { "ref": "fix", "sha": "a" }, "base": { "ref": "main", "sha": "b" } });
        world
            .fake
            .on("GET", &path(&format!("/pulls/{number}")), 200, pull);
    }
    world.github.poll().await.unwrap();

    let board = space.board("boards/work", &signal).await.unwrap();
    for (id, status, state, note) in [
        (
            "merged",
            "shipped",
            "merged",
            "Text\n\nMerged in https://github.test/acme/widgets/pull/5 on ",
        ),
        (
            "closed",
            "todo",
            "closed",
            "Text\n\nClosed without merging on ",
        ),
    ] {
        let card = board.cards.iter().find(|card| card.id == id).unwrap();
        assert!(card.description.starts_with(note), "{}", card.description);
        let card = serde_json::to_value(card).unwrap();
        assert_eq!(
            (&card["status"], &card["pullRequest"]["state"]),
            (&json!(status), &json!(state))
        );
    }
    world.stage.home.stop().await.unwrap();
}
