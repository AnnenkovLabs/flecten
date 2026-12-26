use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

use fl_base::paths::*;
use fl_base::testing::temp_dir;
use fl_base::{Abort, env, time};
use serde_json::json;

#[cfg(unix)]
#[test]
fn a_canonical_path_resolves_links_before_a_missing_end() {
    let dir = temp_dir();
    std::fs::create_dir(dir.join("project")).unwrap();
    std::fs::write(dir.join("file"), "").unwrap();
    std::os::unix::fs::symlink(dir.join("project"), dir.join("alias")).unwrap();
    let canonical = |path: &str| canonical_path(&dir.join(path));
    assert_eq!(canonical("alias").unwrap(), dir.join("project"));
    assert_eq!(
        canonical("alias/a/../b/file.txt").unwrap(),
        dir.join("project/b/file.txt")
    );
    assert!(canonical("file/below").is_err());
    assert!(canonical_existing_path(&dir.join("alias/missing")).is_err());
    assert_eq!(
        resolve_from(Path::new("/a/b"), Path::new("../../../c/./d")),
        Path::new("/c/d")
    );
    assert_eq!(
        relative_posix(&dir, &dir.join("a/b")).as_deref(),
        Some("a/b")
    );
}

#[test]
fn a_session_keeps_its_files_together() {
    let dir = temp_dir();
    let paths = session_paths(&dir, "s-1").unwrap();
    assert_eq!(paths.events, dir.join(".flecten/sessions/s-1/events.jsonl"));
    assert_eq!(project_paths(&dir).lock, dir.join(".flecten/sidecar.lock"));
    assert_eq!(scratch_root(&dir), dir.join(".flecten-scratch"));
}

#[test]
fn the_former_product_name_still_works_in_variables() {
    let read = |name: &str| match name {
        "FLECTEN_A" => Some(String::new()),
        "LIQUID_A" | "LIQUID_B" => Some("old".to_owned()),
        _ => None,
    };
    let product = |suffix| env::product_from(suffix, &read);
    assert_eq!(
        (
            product("A").as_deref(),
            product("B").as_deref(),
            product("C")
        ),
        (Some(""), Some("old"), None)
    );
}

#[cfg(unix)]
#[test]
fn programs_are_found_only_when_they_can_run() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir();
    for (path, mode) in [("a/tool", 0o644), ("b/tool", 0o755)] {
        let path = dir.join(path);
        std::fs::create_dir(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
    }
    let search = std::env::join_paths([dir.join("a"), "".into(), dir.join("b")]).unwrap();
    assert_eq!(env::which_in("tool", &search), Some(dir.join("b/tool")));
    assert_eq!(
        env::which_in(dir.join("b/tool").to_str().unwrap(), "".as_ref()),
        Some(dir.join("b/tool"))
    );
    assert_eq!(env::which_in("none", &search), None);
}

#[cfg(unix)]
#[test]
fn the_project_index_remembers_visits_and_trust() {
    let dir = temp_dir();
    let profile = dir.join("profile");
    let (work, archive) = (dir.join("work"), dir.join("archive"));
    std::fs::create_dir(&work).unwrap();
    std::fs::create_dir(&archive).unwrap();
    std::os::unix::fs::symlink(&work, dir.join("alias")).unwrap();
    assert_eq!(
        read_project_index(&profile).unwrap(),
        ProjectIndex::default()
    );

    select_project(&profile, Some(&archive), 0).unwrap();
    select_project(&profile, Some(&dir.join("alias")), 1000).unwrap();
    set_project_trust(&profile, &work, ProjectTrust::Trusted).unwrap();
    assert_eq!(
        add_project(&profile, &work).unwrap().trust,
        ProjectTrust::Trusted
    );
    let text = std::fs::read_to_string(profile.join("projects.json")).unwrap();
    let expected = json!({
        "version": 1,
        "selected": work,
        "projects": [
            { "path": archive, "name": "archive", "trust": "unknown", "lastOpenedAt": time::iso(0) },
            { "path": work, "name": "work", "trust": "trusted", "lastOpenedAt": time::iso(1000) },
        ],
    });
    assert_eq!(text, fl_base::json::stringify_pretty(&expected) + "\n");

    let index = remove_project(&profile, &work).unwrap();
    assert_eq!((index.selected, index.projects.len()), (None, 1));
    let index = add_server_project(&profile, &work, "Clone").unwrap();
    assert_eq!(index.projects[1].location, Some(ProjectLocation::Server));
    assert_eq!(select_project(&profile, None, 0).unwrap().selected, None);
    assert!(select_project(&profile, Some("work".as_ref()), 0).is_err());
    assert!(select_project(&profile, Some(&profile.join("projects.json")), 0).is_err());
}

#[test]
fn a_damaged_project_index_loses_only_what_is_damaged() {
    let dir = temp_dir();
    let file = dir.join("projects.json");
    let index = json!({
        "version": 1,
        "selected": "relative",
        "projects": [
            { "path": &*dir, "name": "ok", "trust": "unknown", "extra": 1 },
            { "path": "relative", "name": "no", "trust": "unknown" },
            { "path": &*dir, "name": "no", "trust": "maybe" },
            { "path": &*dir, "name": "no", "trust": "trusted", "lastOpenedAt": "yesterday" },
            7,
        ],
    });
    std::fs::write(&file, index.to_string()).unwrap();
    let index = read_project_index(&dir).unwrap();
    assert_eq!(
        (
            index.selected,
            index.projects.len(),
            index.projects[0].name.as_str()
        ),
        (None, 1, "ok")
    );
    for text in ["{", "{\"version\":2,\"projects\":[]}"] {
        std::fs::write(&file, text).unwrap();
        assert_eq!(
            read_project_index(&dir).unwrap_err().code,
            PROJECT_INDEX_BROKEN
        );
        assert!(select_project(&dir, None, 0).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    }
}

fn record(pid: u32, epoch: &str) -> DaemonRecord {
    DaemonRecord {
        name: DAEMON_NAME.into(),
        pid,
        url: "http://127.0.0.1:4100".into(),
        token: "t".repeat(32),
        protocol_version: 1,
        version: "0.2.11".into(),
        epoch: epoch.into(),
        started_at: time::iso(0),
        owned: true,
    }
}

#[test]
fn a_daemon_record_points_only_at_this_machine() {
    let dir = temp_dir();
    assert!(read_daemon_record(&dir).is_none());
    let good = record(7, "e");
    write_daemon_record(&dir, &good).unwrap();
    assert!(read_daemon_record(&dir).is_some_and(|read| read == good));

    let with = |key: &str, value: serde_json::Value| {
        let mut record = serde_json::to_value(&good).unwrap();
        record[key] = value;
        parse_daemon_record(&record.to_string())
    };
    assert_eq!(
        with("url", json!("http://127.0.0.1:4100/")).unwrap().url,
        "http://127.0.0.1:4100"
    );
    assert!(!with("owned", json!("yes")).unwrap().owned);
    let bad = [
        ("url", json!("http://127.0.0.1:4100/path")),
        ("url", json!("http://127.0.0.1:4100@evil.test")),
        ("url", json!("http://localhost:4100")),
        ("url", json!("https://127.0.0.1:4100")),
        ("url", json!("http://127.0.0.1")),
        ("token", json!("short")),
        ("pid", json!(0)),
        ("name", json!("other")),
        ("epoch", json!("")),
        ("version", json!("v".repeat(513))),
    ];
    for (key, value) in bad {
        assert!(with(key, value.clone()).is_none(), "{key} {value}");
    }
}

#[test]
fn a_cursor_names_the_daemon_and_the_place() {
    assert_eq!(format_cursor("a-b", 12), "a-b-12");
    assert_eq!(parse_cursor("a-b-12"), Some(("a-b", 12)));
    for text in [
        "12",
        "-12",
        "a-",
        "a-1x",
        "a-+1",
        "a-9007199254740992",
        "a-00000000000000001",
    ] {
        assert_eq!(parse_cursor(text), None, "{text}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_client_waits_for_another_daemon_instance() {
    let old = record(1, "old");
    let calls = AtomicU32::new(0);
    let locate = || {
        let call = calls.fetch_add(1, Ordering::Relaxed);
        let found = [None, Some(record(1, "old")), Some(record(2, "new"))]
            .into_iter()
            .nth(call as usize);
        Box::pin(async move { found.flatten() }) as fl_base::BoxFuture<'_, _>
    };
    let found = wait_for_replacement(&old, &locate, &Abort::new()).await;
    assert!(found.is_ok_and(|record| record.pid == 2));
    let hangs = || Box::pin(std::future::pending()) as fl_base::BoxFuture<'_, _>;
    let Err(error) = wait_for_replacement(&old, &hangs, &Abort::new()).await else {
        panic!("no daemon")
    };
    assert_eq!(error.message, "the replacement host did not start in time");
}

#[test]
fn update_settings_take_only_what_fits() {
    let settings = UpdateSettings::normalize(&json!({
        "channel": "nightly", "feedUrl": " https://example.test ", "autoCheck": false, "autoDownload": "no",
        "github": { "owner": "a b", "repo": "c" },
    }));
    let expected = json!({
        "channel": "beta", "feedUrl": "https://example.test", "autoCheck": false, "autoDownload": true, "installOnQuit": true,
    });
    assert_eq!(serde_json::to_value(settings).unwrap(), expected);
    assert_eq!(
        UpdateSettings::normalize(&json!(null)).channel,
        UpdateChannel::Beta
    );
    assert!(
        is_github_name("a.b_c-1") && !is_github_name("-a") && !is_github_name(&"a".repeat(101))
    );
}
