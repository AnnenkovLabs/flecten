use std::fs;

use serde_json::{Value, json};

use crate::harness::{Harness, chat};

fn journal(id: &str) -> Value {
    json!([
        {"type": "session.started", "sessionId": id, "provider": "p", "model": "cheap",
         "prompt": "how do we cache thumbnails"},
        {"type": "message.finished", "sessionId": id,
         "text": "Use an LRU. The key is sk-abcdefghijklmnop123456.",
         "reasoning": "", "toolCalls": []},
    ])
}

fn saved() -> Harness {
    Harness::new(|name, args| match name {
        "sessions.list" => json!({"sessions": [chat("s_mine", "Mine"), chat("s_other", "Cache")]}),
        "sessions.get" => json!({"events": journal(args["id"].as_str().unwrap_or_default())}),
        "settings.get" => {
            json!({"settings": {"config": {"provider": "p", "model": "cheap", "providers": {"p": {
            "protocol": "openai-chat", "baseUrl": "http://localhost", "models": {
                "cheap": {"cost": {"input": 1, "output": 2}},
                "dear": {"cost": {"input": 5, "output": 10}},
            }}}}}})
        }
        _ => json!({}),
    })
}

#[tokio::test]
async fn search_numbers_the_message_and_hides_secrets() {
    let harness = saved();
    let found = harness
        .output("s_mine", "chat_search", json!({"query": "lru"}))
        .await;
    assert!(found.contains("chatId: s_other"), "{found}");
    assert!(found.contains("reply to message 1"));
    assert!(!found.contains("sk-abcdefghijklmnop123456"));
}

#[tokio::test]
async fn the_tokens_of_a_chat_are_the_sum_of_its_requests() {
    let harness = Harness::new(|name, _| match name {
        "sessions.list" => json!({"sessions": [chat("s_other", "Cache")]}),
        "sessions.get" => {
            let mut events = journal("s_other").as_array().cloned().expect("events");
            let usage = json!({"type": "usage", "sessionId": "s_other",
                "usage": {"input": 100, "output": 10, "cached": 40}});
            events.extend([usage.clone(), usage]);
            json!({"events": events})
        }
        _ => json!({"settings": {"config": {"provider": "p", "model": "cheap", "providers": {}}}}),
    });
    let spent = harness
        .output(
            "s_mine",
            "chat_tokens_and_cost",
            json!({"chatId": "s_other"}),
        )
        .await;
    assert!(
        spent.contains("200 input tokens (80 from cache), 20 output tokens"),
        "{spent}"
    );
}

#[tokio::test]
async fn delete_needs_an_approval_that_named_the_chats() {
    let harness = saved();
    let own = json!({"chatIds": ["s_mine"]});
    assert!(
        !harness
            .run("s_mine", "chat_delete", own)
            .await
            .0
            .expect("result")
            .ok
    );
    let args = json!({"chatIds": ["s_other"]});
    let first = harness.run("s_mine", "chat_delete", args.clone()).await;
    assert!(first.1.is_none());
    assert!(harness.sent("sessions.delete").is_empty());
    let (done, risk) = harness.run("s_mine", "chat_delete", args).await;
    assert!(risk.expect("named").detail.contains("\"Cache\""));
    assert!(done.expect("deleted").ok);
    assert_eq!(harness.sent("sessions.delete").len(), 1);
}

#[tokio::test]
async fn a_dearer_model_shown_to_one_chat_does_not_switch_another() {
    let harness = saved();
    let args = json!({"model": "p/dear"});
    let shown = harness
        .output("s_mine", "chat_change_model", args.clone())
        .await;
    assert!(shown.contains("not switched yet"), "{shown}");
    let other = harness
        .output("s_other", "chat_change_model", args.clone())
        .await;
    assert!(other.contains("not switched yet"), "{other}");
    assert!(harness.sent("model.set").is_empty());
    let (done, risk) = harness.run("s_other", "chat_change_model", args).await;
    assert!(risk.expect("named").detail.contains("$5 in"));
    assert!(done.expect("switched").ok);
    assert_eq!(harness.sent("model.set")[0]["sessionId"], "s_other");
}

#[tokio::test]
async fn cleanup_removes_only_old_trash_after_it_was_named() {
    let harness = Harness::new(|_, _| json!({}));
    let project = harness.folder.to_path_buf();
    let trash = project.join(".flecten/trash");
    fs::create_dir_all(trash.join("s_ancient")).expect("folder");
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(20 * 86_400);
    let mut ancient = fs::File::options();
    ancient.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_WRITE_ATTRIBUTES, and FILE_FLAG_BACKUP_SEMANTICS as for every folder.
        ancient.access_mode(0x100).custom_flags(0x0200_0000);
    }
    ancient
        .open(trash.join("s_ancient"))
        .and_then(|folder| folder.set_modified(old))
        .expect("an old folder");
    fs::create_dir_all(trash.join("s_fresh")).expect("folder");
    let answered = project.to_string_lossy().into_owned();
    let harness = Harness::new(move |name, _| match name {
        "settings.get" => json!({"settings": {"info": {"cwd": answered}}}),
        _ => json!({}),
    });
    let args = json!({"what": "trash", "olderThanDays": 10});
    let shown = harness
        .output("s_mine", "storage_cleanup", args.clone())
        .await;
    assert!(shown.starts_with("Nothing is removed yet"), "{shown}");
    let elsewhere = harness
        .output("s_other", "storage_cleanup", args.clone())
        .await;
    assert!(
        elsewhere.starts_with("Nothing is removed yet"),
        "{elsewhere}"
    );
    let (done, risk) = harness.run("s_other", "storage_cleanup", args).await;
    assert!(risk.expect("named").detail.contains("s_ancient"));
    assert!(done.expect("removed").ok);
    assert!(!trash.join("s_ancient").exists());
    assert!(trash.join("s_fresh").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn usage_reports_the_disk_without_following_links() {
    let big = fl_base::testing::temp_dir();
    fs::write(big.join("big"), vec![0; 3 << 20]).expect("file");
    let cwd = fl_base::testing::temp_dir();
    let linked = cwd.join(".flecten/linked");
    fs::create_dir_all(&linked).expect("folder");
    std::os::unix::fs::symlink(big.as_ref() as &std::path::Path, linked.join("outside"))
        .expect("link");
    let answered = cwd.to_string_lossy().into_owned();
    let harness = Harness::new(move |name, _| match name {
        "settings.get" => json!({"settings": {"info": {"cwd": answered}}}),
        "sandboxes.list" => json!({"sandboxes": []}),
        _ => json!({}),
    });
    let report = harness.output("s_mine", "storage_usage", json!({})).await;
    assert!(report.contains("- Other: 0 bytes in 0 files"), "{report}");
    assert!(report.contains("Free disk space:"));
}
