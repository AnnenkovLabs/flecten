use std::fs;
use std::time::{Duration, Instant};

use fl_base::paths::{ProjectTrust, project_paths};
use fl_base::testing::temp_dir;
use fl_proto::skills::SkillCard;
use fl_store::project_lock::{lock_project, read_project_lock};
use fl_store::project_trust::{project_trust, save_project_trust};
use fl_store::skill_cards::SkillCardStore;
use serde_json::{Value, json};

use crate::support::{put, read_json, text};

#[tokio::test]
async fn a_project_has_one_core_at_a_time() {
    let dir = temp_dir();
    assert!(read_project_lock(&dir).is_none());
    let lock = lock_project(&dir, Duration::ZERO).await.unwrap();
    let file = read_json(&project_paths(&dir).lock);
    assert_eq!(file["pid"], std::process::id());
    assert!(lock_project(&dir, Duration::ZERO).await.is_err());

    let (root, started) = (dir.to_owned(), Instant::now());
    let next = tokio::spawn(async move { lock_project(&root, Duration::from_secs(5)).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(lock);
    let next = next.await.unwrap().unwrap();
    assert!(started.elapsed() < Duration::from_secs(4));
    next.release();
    assert!(!project_paths(&dir).lock.exists());
}

#[cfg(unix)]
#[tokio::test]
async fn the_lock_of_a_dead_core_is_taken_over_and_a_live_one_is_shown() {
    let dir = temp_dir();
    let path = project_paths(&dir).lock;
    let holder =
        |pid: u32| json!({ "pid": pid, "token": "t", "startedAt": crate::support::TS }).to_string();
    let mut child = std::process::Command::new("true").spawn().unwrap();
    child.wait().unwrap();
    put(&path, holder(child.id()));
    drop(lock_project(&dir, Duration::ZERO).await.unwrap());

    let other = std::os::unix::process::parent_id();
    put(&path, holder(other));
    assert_eq!(read_project_lock(&dir).unwrap().pid, other);
    assert!(lock_project(&dir, Duration::ZERO).await.is_err());
    assert_eq!(read_json(&path)["pid"], other);
}

#[test]
fn trust_belongs_to_the_real_folder() {
    let dir = temp_dir();
    let project = dir.join("project");
    fs::create_dir_all(&project).unwrap();
    assert_eq!(project_trust(&dir, None).unwrap(), ProjectTrust::Trusted);
    assert_eq!(
        project_trust(&dir, Some(&project)).unwrap(),
        ProjectTrust::Unknown
    );
    save_project_trust(&dir, &project, ProjectTrust::Trusted).unwrap();
    assert_eq!(
        project_trust(&dir, Some(&project)).unwrap(),
        ProjectTrust::Trusted
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&project, dir.join("link")).unwrap();
        assert_eq!(
            project_trust(&dir, Some(&dir.join("link"))).unwrap(),
            ProjectTrust::Trusted
        );
    }
    save_project_trust(&dir, &project, ProjectTrust::Untrusted).unwrap();
    assert_eq!(
        project_trust(&dir, Some(&project)).unwrap(),
        ProjectTrust::Untrusted
    );
}

fn card(changes: &str) -> SkillCard {
    let card = json!({ "situations": ["a", "b", "c"], "changes": changes, "notFor": ["x"], "closest": [], "when": "now" });
    serde_json::from_value(card).unwrap()
}

#[tokio::test]
async fn skill_cards_are_kept_by_the_text_of_the_skill() {
    let dir = temp_dir();
    let path = dir.join("skill-cards.json");
    let store = SkillCardStore::new(path.clone());
    assert!(store.read().await.unwrap().cards.is_empty());
    let (one, two) = ("a".repeat(64), "b".repeat(64));
    let writes = (
        store.save_card(&one, card("first")),
        store.save_card(&two, card("second")),
    );
    let model =
        store.save_model(serde_json::from_value(json!({ "provider": "p", "model": "m" })).unwrap());
    let saved = tokio::join!(writes.0, writes.1, model);
    saved.0.and(saved.1).and(saved.2).unwrap();
    let cards = store.read().await.unwrap();
    assert_eq!(
        (&cards.cards[&one], &cards.cards[&two]),
        (&card("first"), &card("second"))
    );
    assert_eq!(cards.model.unwrap().model, "m");
    let file = read_json(&path);
    let keys: Vec<&String> = file.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["schemaVersion", "model", "cards"]);

    // The oldest card goes when there are too many.
    let shown = serde_json::to_value(card("many")).unwrap();
    let many = (0..2000)
        .map(|number| (format!("r{number}"), shown.clone()))
        .collect();
    put(
        &path,
        json!({ "schemaVersion": 1, "cards": Value::Object(many) }).to_string(),
    );
    store.save_card(&one, card("new")).await.unwrap();
    let cards = store.read().await.unwrap().cards;
    assert_eq!(
        (
            cards.len(),
            cards.contains_key("r0"),
            cards.contains_key("r1")
        ),
        (2000, false, true)
    );

    for damaged in [
        "{",
        r#"{"schemaVersion":2,"cards":{}}"#,
        r#"{"schemaVersion":1,"cards":{"a":{}}}"#,
    ] {
        put(&path, damaged);
        let error = store.save_card(&one, card("new")).await.unwrap_err();
        assert!(error.message.starts_with("Cannot read the skill cards in "));
        assert_eq!(text(&path), damaged);
    }
}
