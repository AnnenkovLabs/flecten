use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

use fl_base::Abort;
use fl_base::testing::temp_dir;
use fl_events::Event;
use fl_events::approval::{
    ApprovalChoice, PermissionAction, PermissionPolicy, PermissionRequest, PermissionRule,
};
use fl_events::page_command::{PageRead, PageSearch};
use fl_policy::{RuleEngine, RuleEngineOptions};
use fl_ports::{CommandInput, PermissionEngine, SessionLogs};
use fl_session_host::{
    HistoryPages, MAX_IPC_LINE_BYTES, ReplaySkills, session_model_history, session_pages,
};
use serde_json::{Value, json};

use crate::support::{event, record, started, storage};

#[tokio::test]
async fn a_long_history_comes_in_parts_of_one_reading() {
    let pages = HistoryPages::default();
    let reads = AtomicUsize::new(0);
    let events: Vec<_> = (0..12)
        .map(|at| json!({ "text": "я".repeat(430_000), "timestamp": at }))
        .collect();
    let history = json!({ "sessionId": "s_large", "seq": 12, "events": events });
    let load = async |token: Option<&str>, session: &str| -> fl_base::Result<Value> {
        let mut input = json!({ "type": "events.replay", "paged": true });
        if let Some(token) = token {
            input["pageToken"] = token.into();
        }
        let input = CommandInput::parse(input).unwrap();
        let read = Box::pin(async {
            reads.fetch_add(1, SeqCst);
            Ok(history.clone())
        });
        let page = pages.page(&input, session, read).await?;
        assert!(page.to_string().len() < MAX_IPC_LINE_BYTES);
        Ok(page)
    };
    let mut page = load(None, "s_large").await.unwrap();
    let first = page["nextPage"].as_str().unwrap().to_owned();
    let wrong = load(Some(&first), "s_wrong").await.unwrap_err();
    assert_eq!(wrong.message, "History page expired or unavailable");
    let mut seen = Vec::new();
    loop {
        assert_eq!(page["seq"], 12);
        let part = page["events"].as_array().unwrap();
        seen.extend(
            part.iter()
                .map(|event| event["timestamp"].as_u64().unwrap()),
        );
        match page["nextPage"].as_str() {
            Some(token) => page = load(Some(token), "s_large").await.unwrap(),
            None => break,
        }
    }
    assert_eq!(seen, (0..12).collect::<Vec<_>>());
    assert_eq!(reads.load(SeqCst), 1);
    assert!(
        load(Some(&first), "s_large").await.is_err(),
        "a token works once"
    );

    let whole = CommandInput::parse(json!({ "type": "events.replay" })).unwrap();
    let read = Box::pin(async { Ok(history.clone()) });
    assert_eq!(pages.page(&whole, "s_large", read).await.unwrap(), history);
    let paged = CommandInput::parse(json!({ "type": "events.replay", "paged": true })).unwrap();
    let huge = json!({ "events": ["x".repeat(MAX_IPC_LINE_BYTES)] });
    let refused = pages
        .page(&paged, "s", Box::pin(async { Ok(huge) }))
        .await
        .unwrap_err();
    assert_eq!(
        refused.message,
        "A history entry exceeds the transport limit"
    );
}

#[tokio::test(start_paused = true)]
async fn a_history_nobody_reads_on_is_forgotten() {
    let pages = HistoryPages::default();
    let long = "x".repeat(3 * 1024 * 1024);
    let history = json!({ "events": [long, long] });
    let paged = json!({ "type": "events.replay", "paged": true });
    let mut tokens = Vec::new();
    for _ in 0..5 {
        let input = CommandInput::parse(paged.clone()).unwrap();
        let read = Box::pin(async { Ok(history.clone()) });
        let page = pages.page(&input, "s", read).await.unwrap();
        tokens.push(page["nextPage"].as_str().unwrap().to_owned());
    }
    let next = async |token: &str| {
        let mut input = paged.clone();
        input["pageToken"] = token.into();
        let input = CommandInput::parse(input).unwrap();
        pages
            .page(&input, "s", Box::pin(async { Ok(Value::Null) }))
            .await
            .is_ok()
    };
    assert!(!next(&tokens[0]).await, "only four are kept");
    assert!(next(&tokens[1]).await);
    tokio::time::sleep(std::time::Duration::from_secs(46)).await;
    assert!(!next(&tokens[4]).await);
}

#[tokio::test]
async fn a_branch_has_its_own_pages_skills_and_conversation() {
    let dir = temp_dir();
    let storage = storage(&dir);
    let compacted = |page: u64, summary: &str| {
        event(json!({
            "type": "context.compacted", "sessionId": "s", "page": page, "summary": summary,
            "kept": 0, "pruned": 0,
        }))
    };
    let pages = session_pages(&storage);
    let writer = pages("s", None);
    let write = async |page: u32, text: &str| {
        writer
            .write(page, text.into(), Some(text.into()), Abort::new())
            .await
            .unwrap();
    };
    record(&storage, [started("s", "preserved")]).await;
    write(1, "preserved page").await;
    record(
        &storage,
        [compacted(1, "preserved summary"), started("s", "original")],
    )
    .await;
    let target = storage.envelopes("s").await.unwrap().last().unwrap().seq;
    let skill = event(json!({
        "type": "tool.finished", "sessionId": "s",
        "call": { "id": "k", "name": "skill", "args": {} },
        "result": { "ok": true, "output": "hidden skill" },
    }));
    let other = event(json!({
        "type": "tool.finished", "sessionId": "s",
        "call": { "id": "r", "name": "read", "args": {} },
        "result": { "ok": true, "output": "file" },
    }));
    record(&storage, [skill, other]).await;
    write(2, "hidden page").await;
    record(&storage, [compacted(2, "hidden summary")]).await;

    let active: Arc<Mutex<Vec<(String, usize)>>> = Arc::default();
    let seen = Arc::clone(&active);
    let replay: ReplaySkills = Arc::new(move |id: &str, events: &[Event]| {
        seen.lock().unwrap().push((id.to_owned(), events.len()));
    });
    session_model_history(&dir, "s", &*storage, &replay, None)
        .await
        .unwrap();
    assert_eq!(*active.lock().unwrap(), [("s".to_owned(), 1)]);
    let edit = event(json!({
        "type": "history.edited", "sessionId": "s", "branchId": "edited",
        "parentBranchId": "original", "messageId": format!("m_{target}"), "targetSequence": target,
    }));
    record(&storage, [edit, started("s", "revised")]).await;

    let scoped = pages("s", None);
    assert_eq!(
        scoped.count().await.unwrap(),
        2,
        "numbers go on after the pages of every branch"
    );
    let archive = scoped.archive().unwrap();
    let listed = archive.list(None).await.data.unwrap();
    assert_eq!(listed, json!({ "kind": "context_pages", "pages": [1] }));
    let read = PageRead {
        page: 2,
        kind: None,
        offset: None,
        limit: None,
    };
    assert!(!archive.read(read, None).await.ok);
    let search = PageSearch {
        query: "hidden".into(),
        page: None,
        limit: None,
    };
    assert!(
        archive
            .search(search, None)
            .await
            .output
            .contains("No archived matches")
    );
    scoped
        .write(3, "new page".into(), None, Abort::new())
        .await
        .unwrap();
    assert_eq!(
        archive.list(None).await.data.unwrap()["pages"],
        json!([1, 3])
    );

    let history = session_model_history(&dir, "s", &*storage, &replay, None)
        .await
        .unwrap();
    assert_eq!(
        active.lock().unwrap().last().unwrap().1,
        0,
        "the skill is not active any more"
    );
    let told = serde_json::to_string(&history).unwrap();
    assert!(
        !told.contains("hidden") && !told.contains("original"),
        "{told}"
    );
    assert!(
        told.contains("preserved summary") && told.contains("revised"),
        "{told}"
    );
    let unknown = session_model_history(&dir, "s_new", &*storage, &replay, None)
        .await
        .unwrap();
    assert!(unknown.is_empty());
}

#[tokio::test]
async fn what_the_user_allowed_for_the_chat_holds_after_a_restart() {
    let dir = temp_dir();
    let storage = storage(&dir);
    let rules = || {
        let ask = PermissionRule::new(PermissionAction::Shell, PermissionPolicy::Ask);
        RuleEngine::new(
            RuleEngineOptions {
                rules: vec![ask],
                ..Default::default()
            },
            None,
            None,
        )
    };
    let request = PermissionRequest {
        session_id: Some("s".into()),
        ..PermissionRequest::new(PermissionAction::Shell, "bash", "/work")
    };
    let before = rules();
    let id = before.decide(&request).approval_id.unwrap();
    before
        .approve(&id, ApprovalChoice::AllowSession, None)
        .unwrap();
    let allowed = event(json!({
        "type": "approval.resolved", "sessionId": "s", "id": id, "choice": "allow_session",
        "by": "user", "sessionGrant": before.session_grant(&request).unwrap(),
    }));
    record(&storage, [started("s", "go"), allowed]).await;
    let after = rules();
    let replay: ReplaySkills = Arc::new(|_: &str, _: &[Event]| {});
    session_model_history(&dir, "s", &*storage, &replay, Some(&after))
        .await
        .unwrap();
    assert_eq!(after.check(&request).policy, PermissionPolicy::Allow);
}
