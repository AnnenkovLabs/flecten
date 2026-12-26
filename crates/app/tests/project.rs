use std::path::Path;

use serde_json::{Value, json};

use crate::provider::serve;
use crate::support::{CHAT, Home, Sidecar};

async fn atlas(sidecar: &mut Sidecar, kind: &str, fields: Value) -> Value {
    let mut command = json!({ "type": kind, "space": "project" });
    command
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    sidecar.ask(command).await
}

#[tokio::test]
async fn pages_and_boards_of_the_atlas_go_through_the_window() {
    let home = Home::new(&serve(Vec::new()).await);
    let mut sidecar = home.start();
    let text = "---\r\ntitle: Auth\r\nowner:   'A: B'  # keep\r\ntags:\r\n  - auth\r\n---\r\nUse it.  \r\n\r\nLast";
    let page = json!({ "path": "specs/auth.md", "text": text, "expectedRevision": null });
    let made = atlas(&mut sidecar, "atlas.write", page.clone()).await;
    let tree = atlas(&mut sidecar, "atlas.tree", json!({})).await;
    let entry = tree["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["path"] == "specs/auth.md");
    let entry = entry.unwrap();
    assert_eq!(
        (&entry["title"], &entry["author"]),
        (&json!("Auth"), &json!("user"))
    );
    let linked = json!({ "path": "specs/auth.md", "sessionId": "s_test" });
    assert_eq!(atlas(&mut sidecar, "atlas.link", linked).await["ok"], true);
    let read = atlas(
        &mut sidecar,
        "atlas.read",
        json!({ "path": "specs/auth.md" }),
    )
    .await;
    let shown = read["text"].as_str().unwrap();
    assert!(
        shown.contains("owner:   'A: B'  # keep\r\n") && shown.ends_with("Use it.  \r\n\r\nLast")
    );
    let file = home.project.join(".atlas/specs/auth.md");
    assert_eq!(shown, std::fs::read_to_string(file).unwrap());

    let mut late = page;
    late["expectedRevision"] = made["revision"].clone();
    let conflict = atlas(&mut sidecar, "atlas.write", late).await;
    assert_eq!(conflict["ok"], false);
    assert_eq!(
        (&conflict["code"], &conflict["revision"]),
        (&json!("conflict"), &read["revision"])
    );
    let outside = atlas(
        &mut sidecar,
        "atlas.read",
        json!({ "path": "../escape.md" }),
    )
    .await;
    assert_eq!(outside["code"], "invalid_path");

    let now = "2026-10-20T10:00:00.000Z";
    let board = json!({ "id": "work", "name": "Work", "createdAt": now, "updatedAt": now,
        "columns": [{ "id": "open", "title": "Open" }] });
    let card = json!({ "id": "task", "title": "Review", "description": "Read it.", "status": "open",
        "createdAt": now, "updatedAt": now });
    atlas(
        &mut sidecar,
        "atlas.board.save",
        json!({ "path": "boards/work", "board": board }),
    )
    .await;
    let saved = atlas(
        &mut sidecar,
        "atlas.card.save",
        json!({ "board": "boards/work", "card": card }),
    )
    .await;
    let shown = atlas(
        &mut sidecar,
        "atlas.board.get",
        json!({ "path": "boards/work" }),
    )
    .await;
    let shown = &shown["cards"][0];
    assert_eq!(
        (&shown["id"], &shown["description"]),
        (&json!("task"), &json!("Read it."))
    );
    assert_eq!(
        (&shown["status"], &shown["revision"]),
        (&json!("open"), &saved["revision"])
    );

    let mut old = board;
    old["id"] = "old".into();
    old["scope"] = json!({ "kind": "project", "path": home.project });
    old["cards"] = json!([{ "id": "task", "title": "Review", "columnId": "open", "createdAt": now, "updatedAt": now }]);
    let state = json!({ "state": { "version": 1, "activeBoardId": "old", "boards": [old] } });
    let imported = atlas(&mut sidecar, "atlas.import.kanban", state.clone()).await;
    assert_eq!(
        imported["boards"],
        json!([{ "id": "old", "space": "project", "path": "boards/old" }])
    );
    assert_eq!(
        atlas(&mut sidecar, "atlas.import.kanban", state).await["boards"],
        json!([])
    );
    sidecar.end().await;
}

fn journal(project: &Path, id: &str, events: Vec<Value>) {
    let folder = project.join(".flecten/sessions").join(id);
    std::fs::create_dir_all(&folder).unwrap();
    let line = |(index, mut event): (usize, Value)| {
        event["sessionId"] = id.into();
        let ts = format!("2026-10-20T10:00:{index:02}.000Z");
        format!(
            "{}\n",
            json!({ "seq": index + 1, "ts": ts, "schemaVersion": 1, "sessionId": id, "event": event })
        )
    };
    let lines: String = events.into_iter().enumerate().map(line).collect();
    std::fs::write(folder.join("events.jsonl"), lines).unwrap();
}

#[tokio::test]
async fn work_that_was_left_unfinished_is_listed_with_its_place() {
    let home = Home::with(&serve(Vec::new()).await, |config| {
        config["sessions"] = json!({ "autoResume": false });
    });
    let started =
        json!({ "type": "session.started", "provider": "t", "model": "t", "prompt": "Task" });
    let finished = |reason: &str| {
        json!({ "type": "session.finished", "result": { "sessionId": "s", "pass": true, "stopReason": reason,
            "summary": "", "turns": 1, "usage": { "input": 1, "output": 1, "cached": 0 } } })
    };
    let accepted = |phase: &str| {
        let criterion = json!({ "id": "c", "description": "It works", "evidenceRequirement": "model_assertion" });
        let assignment = json!({ "objective": "Do it", "userConstraints": [], "expectedOutputs": ["It"],
            "acceptanceCriteria": [criterion] });
        json!({ "type": "worker.acceptance", "acceptance": { "taskId": "t", "revision": 1,
            "assignment": assignment, "legacy": false, "phase": phase, "directions": [],
            "criteria": [{ "id": "c", "status": "open" }] } })
    };
    let state = |approvals: Value| {
        json!({ "type": "session.state", "state": { "sessionId": "s", "epoch": "e", "revision": 1,
            "phase": "running", "running": true, "interrupted": false, "turns": 1, "queue": [],
            "approvals": approvals, "questions": [], "jobs": [] } })
    };
    let open = json!([{ "id": "a1", "callId": "c1", "tool": "bash", "action": "shell", "target": "ls",
        "reason": "ask", "expiresAt": 1 }]);
    let note = json!({ "type": "message.finished", "text": "Next step\nmore", "reasoning": "", "toolCalls": [] });
    let cut = json!({ "type": "run.interrupted", "at": 1, "reason": "The process stopped." });
    let all = [
        (
            "done",
            vec![started.clone(), note.clone(), finished("done")],
        ),
        (
            "accepted",
            vec![started.clone(), finished("stopped"), accepted("accepted")],
        ),
        (
            "answered",
            vec![
                started.clone(),
                state(open.clone()),
                state(json!([])),
                finished("done"),
            ],
        ),
        (
            "stopped",
            vec![started.clone(), note.clone(), finished("stopped")],
        ),
        (
            "refused",
            vec![started.clone(), finished("end"), accepted("stopped")],
        ),
        ("interrupted", vec![started.clone(), note, cut.clone()]),
        ("waiting", vec![started.clone(), state(open), cut]),
        (
            "again",
            vec![
                started.clone(),
                finished("done"),
                accepted("accepted"),
                started,
                finished("stopped"),
            ],
        ),
    ];
    home.opened().await;
    for (id, events) in all {
        journal(&home.project, id, events);
    }
    let mut sidecar = home.start();
    let read = sidecar
        .get(json!({ "type": "atlas.unfinished", "space": "project" }))
        .await;
    let mut listed: Vec<(&str, &str, &str)> = read["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            let text = |name: &str| item[name].as_str().unwrap();
            (text("sessionId"), text("state"), text("where"))
        })
        .collect();
    listed.sort_unstable();
    let wanted = [
        ("again", "stopped", ""),
        ("interrupted", "interrupted", "Next step"),
        ("refused", "stopped", ""),
        ("stopped", "stopped", "Next step"),
        ("waiting", "waiting", ""),
    ];
    assert_eq!(listed, wanted);
    sidecar.end().await;
}

#[tokio::test]
async fn a_word_the_person_explains_reaches_the_model_and_can_be_forgotten() {
    let provider = serve(Vec::new()).await;
    let home = Home::new(&provider);
    home.opened().await;
    let folder = home.project.join(".flecten/dictionary");
    std::fs::create_dir_all(&folder).unwrap();
    let design = include_str!("../../context/src/dictionary/data/design.json");
    let design: Value = serde_json::from_str(design).unwrap();
    let cache =
        json!({ "schemaVersion": 1, "syncedAt": fl_base::time::now_iso(), "categories": [design] });
    std::fs::write(folder.join("public.json"), cache.to_string()).unwrap();
    let mut sidecar = home.start();
    let listed = sidecar.get(json!({ "type": "dictionary.list" })).await;
    let entries = listed["dictionary"]["entries"].as_array().unwrap();
    assert!(
        entries.iter().any(|entry| entry["id"] == "oh-my-pi"),
        "an older cache hides no entry"
    );
    let mut entry = entries
        .iter()
        .find(|entry| entry["id"] == "liquid-glass")
        .unwrap()
        .clone();
    for field in ["source", "revision"] {
        entry.as_object_mut().unwrap().shift_remove(field);
    }
    let bad = json!({ "type": "dictionary.save", "entry": { "id": "../escape", "term": "bad" } });
    assert_eq!(sidecar.ask(bad).await["ok"], false);
    let memory = home.project.join(".flecten/memory.json");
    assert!(!memory.exists());
    let missing = json!({ "type": "dictionary.forget", "id": "missing", "expectedRevision": 0 });
    assert_eq!(sidecar.ask(missing).await["ok"], false);

    let public = entry["definition"].as_str().unwrap()[..40].to_owned();
    entry["definition"] = "LOCAL_MEANING with refraction.".into();
    let save = json!({ "type": "dictionary.save", "entry": entry, "expectedRevision": 0 });
    let saved = sidecar.get(save.clone()).await;
    let same: Vec<&Value> = saved["dictionary"]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["id"] == "liquid-glass")
        .collect();
    assert_eq!(same.len(), 2);
    assert_eq!(
        (&same[1]["source"], &same[1]["revision"]),
        (&json!("local"), &json!(1))
    );
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(&memory).unwrap()).unwrap();
    assert_eq!(kept["records"][0]["dictionary"], entry);

    sidecar
        .send(json!({ "type": "run", "prompt": "Make it Liquid Glass", "sessionId": CHAT }))
        .await;
    assert_eq!(
        sidecar.of("session.started").await["prompt"],
        "Make it Liquid Glass"
    );
    sidecar.finished(CHAT).await;
    assert!(provider.last().to_string().contains("LOCAL_MEANING"));
    let mut stale = save;
    stale["entry"]["definition"] = "Stale".into();
    let refused = sidecar.ask(stale).await;
    assert!(
        refused["error"]
            .as_str()
            .unwrap()
            .contains("revision conflict"),
        "{refused}"
    );
    let forget =
        json!({ "type": "dictionary.forget", "id": "liquid-glass", "expectedRevision": 1 });
    let left = sidecar.get(forget).await;
    let left = left["dictionary"]["entries"].as_array().unwrap();
    assert_eq!(
        left.iter()
            .find(|entry| entry["id"] == "liquid-glass")
            .unwrap()["source"],
        "public"
    );
    sidecar.run(CHAT, "Make it Liquid Glass").await;
    let asked = provider.last().to_string();
    assert!(
        !asked.contains("LOCAL_MEANING") && asked.contains(&public),
        "{public}"
    );

    // A word in another layout or alphabet is only suggested, and the chat keeps the exact words.
    let prompt = "  Сравни o-маи-паи с харнессом.\n";
    sidecar.run("s_words", prompt).await;
    let asked = provider.last().to_string();
    for part in [
        "Oh My Pi (OMP) is an AI coding agent harness",
        "Oh My Posh is a separate",
        "not proof of intent",
    ] {
        assert!(asked.contains(part), "{part}");
    }
    let read = sidecar
        .get(json!({ "type": "sessions.get", "id": "s_words" }))
        .await;
    let begun = read["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["type"] == "session.started");
    assert_eq!(begun.unwrap()["prompt"], prompt);
    assert!(!read["events"].to_string().contains("# Dictionary"));
    let long = "a".repeat(80);
    let save = json!({ "type": "dictionary.save", "entry": { "id": "long", "term": "Long", "category": long,
        "definition": "Valid." } });
    let saved = sidecar.get(save).await;
    assert!(saved["dictionary"].to_string().contains(&long));
    sidecar.end().await;
}
