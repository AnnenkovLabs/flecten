use std::fs;

use fl_base::testing::temp_dir;
use fl_events::storage::SessionListOptions;
use fl_ports::SessionLogs;
use fl_proto_services::lines::{LINES_HOME_DIR, LinesTaskMode};
use fl_session_host::LineOrigins;
use serde_json::json;

use crate::support::{put, record, started, storage};

#[tokio::test]
async fn a_task_of_a_line_is_known_by_the_lists_of_the_lines() {
    let dir = temp_dir();
    let project = dir.join("project");
    fs::create_dir(&project).unwrap();
    let logs = storage(&project);
    record(&logs, [started("s_task", "go"), started("s_own", "go")]).await;
    let home = dir.join("profile").join(LINES_HOME_DIR);
    put(
        &home.join("lines.json"),
        r#"[{"id":"main"},{"id":"../away"},{"id":"torn"},7]"#,
    );
    let tasks = json!([
        { "sessionId": "s_task", "project": project },
        { "sessionId": "s_own", "project": "/elsewhere" },
        { "broken": true },
    ]);
    put(&home.join("main/tasks.json"), tasks.to_string());
    put(&home.join("torn/tasks.json"), "{torn");

    let origins = LineOrigins::new(Some(dir.join("profile")));
    assert!(origins.owns(&project, Some("s_task")));
    assert!(!origins.owns(&project, Some("s_own")) && !origins.owns(&project, None));
    let sessions = logs.list(SessionListOptions::default()).await.unwrap();
    let listed = serde_json::to_value(origins.list(&project, sessions)).unwrap();
    for session in listed.as_array().unwrap() {
        let is_task = session["id"] == "s_task";
        assert_eq!(session["origin"] == "lines", is_task, "{session}");
        assert_eq!(session["lineId"] == "main", is_task, "{session}");
    }

    origins.delegate("s_new", LinesTaskMode::Deep);
    let mut first = started("s_new", "go");
    assert_eq!(origins.mark(&mut first), Some(LinesTaskMode::Deep));
    assert_eq!(serde_json::to_value(&first).unwrap()["origin"], "lines");
    assert_eq!(origins.mark(&mut started("s_new", "again")), None);
    assert!(origins.owns(&project, Some("s_new")));
}
