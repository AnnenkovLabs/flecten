use fl_base::testing::temp_dir;
use fl_daemon_core::workspace_id;
use serde_json::json;

use crate::raw::{Answer, ask};
use crate::support::{Daemon, Setup, code, daemon};

async fn get(daemon: &Daemon, request: &str) -> Answer {
    ask(
        daemon,
        request,
        &[("authorization", &format!("Bearer {}", daemon.token))],
        "",
    )
    .await
}

async fn post(daemon: &Daemon, path: &str, kind: &str, body: &str) -> Answer {
    let bearer = format!("Bearer {}", daemon.token);
    let headers = [("authorization", bearer.as_str()), ("content-type", kind)];
    ask(daemon, &format!("POST {path}"), &headers, body).await
}

#[tokio::test]
async fn refuses_before_routing_unless_host_origin_and_token_all_pass() {
    let daemon = daemon(Setup::default()).await;
    let port = daemon.server.address().port();
    let bearer = format!("Bearer {}", daemon.token);

    let anonymous = ask(&daemon, "GET /v1/hello", &[], "").await;
    assert_eq!(anonymous.code(), (401, "unauthenticated"));
    assert!(
        anonymous
            .headers
            .contains("www-authenticate: bearer realm=\"flectend\"")
    );
    assert!(
        anonymous
            .headers
            .contains("content-type: application/problem+json; charset=utf-8")
    );
    assert!(anonymous.headers.contains("cache-control: no-store"));
    assert!(!anonymous.headers.contains("access-control-allow-origin"));
    assert_eq!(
        anonymous.body,
        json!({
            "type": "about:blank", "title": "Unauthorized", "status": 401, "code": "unauthenticated",
            "detail": "a valid bearer token is required",
        })
    );

    for wrong in [
        "Bearer wrong",
        &format!("Basic {}", daemon.token),
        &daemon.token,
        "",
    ] {
        let answer = ask(&daemon, "GET /v1/hello", &[("authorization", wrong)], "").await;
        assert_eq!(answer.status, 401, "{wrong}");
    }
    // A caller without the token cannot tell a route that exists from one that does not.
    for path in ["GET /nowhere", "GET /v1/workspaces/ws_x/socket"] {
        assert_eq!(ask(&daemon, path, &[], "").await.status, 401);
    }

    let with = |host: String, origin: Option<String>| {
        let mut headers = vec![("authorization", bearer.clone()), ("host", host)];
        headers.extend(origin.map(|origin| ("origin", origin)));
        headers
    };
    for (headers, expected) in [
        (
            with(format!("attacker.example:{port}"), None),
            (421, "misdirected_request"),
        ),
        (
            with(
                format!("127.0.0.1:{port}"),
                Some(format!("http://127.0.0.1:{port}")),
            ),
            (403, "origin_forbidden"),
        ),
        (with(format!("LOCALHOST:{port}"), None), (200, "")),
    ] {
        let headers: Vec<_> = headers
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        assert_eq!(
            ask(&daemon, "GET /v1/hello", &headers, "").await.code(),
            expected
        );
    }
}

#[tokio::test]
async fn answers_unknown_paths_wrong_methods_and_bad_bodies_with_problem_details() {
    let daemon = daemon(Setup::default()).await;
    let folder = temp_dir();
    let cwd = folder.to_str().unwrap();
    for (request, expected) in [
        ("GET /v1/nothing", (404, "not_found")),
        ("GET /v2/hello", (404, "not_found")),
        ("GET /v1", (404, "not_found")),
        ("GET /v1/workspaces/a/b/c", (404, "not_found")),
        ("GET /v1/remote", (404, "not_found")),
        ("POST /v1/hello", (405, "method_not_allowed")),
        ("GET /v1/shutdown", (405, "method_not_allowed")),
        ("GET /v1/restart", (405, "method_not_allowed")),
        (
            "DELETE /v1/workspaces/ws_missing",
            (404, "workspace_not_found"),
        ),
        ("GET //v1/workspaces/../hello", (200, "")),
    ] {
        assert_eq!(get(&daemon, request).await.code(), expected, "{request}");
    }
    let wrong = get(&daemon, "DELETE /v1/workspaces").await;
    assert_eq!(wrong.body["detail"], "use GET or POST");

    let open = json!({ "cwd": cwd }).to_string();
    for (kind, body, expected) in [
        ("text/plain", open.as_str(), (415, "unsupported_media_type")),
        (
            "application/x-www-form-urlencoded",
            &open,
            (415, "unsupported_media_type"),
        ),
        ("application/json", "{not json", (400, "invalid_json")),
        (
            "application/json",
            r#"{"cwd":"relative/path"}"#,
            (422, "invalid_workspace"),
        ),
        (
            "application/json",
            &json!({ "cwd": folder.join("missing") }).to_string(),
            (422, "invalid_workspace"),
        ),
        (
            "application/json",
            &json!({ "cwd": cwd, "extra": true }).to_string(),
            (422, "invalid_workspace"),
        ),
        (
            "application/json",
            r#"{"projectless":true}"#,
            (422, "invalid_workspace"),
        ),
        ("application/json", "[]", (422, "invalid_workspace")),
        ("Application/JSON; charset=utf-8", &open, (200, "")),
    ] {
        let answer = post(&daemon, "/v1/workspaces", kind, body).await;
        assert_eq!(answer.code(), expected, "{kind} {body}");
    }
    // Its sender sees the answer, not a broken connection.
    let long = format!("\"{}\"", "x".repeat(5 * 1024 * 1024));
    let answer = post(&daemon, "/v1/workspaces", "application/json", &long).await;
    assert_eq!(answer.code(), (413, "too_large"));
}

#[tokio::test]
async fn addresses_a_folder_by_a_stable_id_and_refuses_the_other_project_mode() {
    let daemon = daemon(Setup::default()).await;
    let (folder, second) = (temp_dir(), temp_dir());
    let cwd = folder.to_str().unwrap();
    let first = daemon.client.open(cwd, false).await.unwrap();
    assert_eq!(first.id, workspace_id(cwd));
    assert_eq!(first.id.len(), 19);
    assert_eq!((first.cwd.as_str(), first.projectless), (cwd, false));

    let again = daemon
        .client
        .open(&format!("{cwd}/."), false)
        .await
        .unwrap();
    assert_eq!(again.id, first.id);
    assert_eq!(daemon.script.starts(), 1);
    assert_eq!(
        code(daemon.client.open(cwd, true).await),
        (409, "workspace_conflict".into())
    );

    let other = daemon
        .client
        .open(second.to_str().unwrap(), true)
        .await
        .unwrap();
    assert!(other.projectless);
    let ids: Vec<_> = daemon
        .client
        .workspaces()
        .await
        .unwrap()
        .into_iter()
        .map(|one| one.id)
        .collect();
    assert_eq!(ids, [first.id, other.id]);
}

#[tokio::test]
async fn validates_the_envelope_and_the_workspace_of_a_command() {
    let daemon = daemon(Setup::default()).await;
    let folder = temp_dir();
    let id = daemon.running(folder.to_str().unwrap()).await.id;
    let commands = format!("/v1/workspaces/{id}/commands");
    for command in [
        json!({ "type": "no.such.command" }),
        json!({ "requestId": "r" }),
        json!({ "type": "status", "requestId": 7 }),
        json!("status"),
    ] {
        let answer = post(&daemon, &commands, "application/json", &command.to_string()).await;
        assert_eq!(answer.code(), (422, "invalid_command"), "{command}");
    }
    let plain = post(&daemon, &commands, "text/plain", "{}").await;
    assert_eq!(plain.code(), (415, "unsupported_media_type"));
    let missing = "/v1/workspaces/ws_missing/commands";
    let answer = post(&daemon, missing, "application/json", r#"{"type":"status"}"#).await;
    assert_eq!(answer.code(), (404, "workspace_not_found"));
    for (request, expected) in [
        (format!("GET {commands}"), (405, "method_not_allowed")),
        (
            format!("GET /v1/workspaces/{id}/unknown"),
            (404, "not_found"),
        ),
        (
            format!("GET /v1/workspaces/{id}/protocol/x/y"),
            (404, "not_found"),
        ),
        (
            format!("GET /v1/workspaces/{id}/socket"),
            (426, "upgrade_required"),
        ),
        (
            format!("POST /v1/workspaces/{id}/events"),
            (405, "method_not_allowed"),
        ),
        (
            format!("GET /v1/workspaces/{id}/events?client=not%20valid"),
            (422, "invalid_client"),
        ),
    ] {
        assert_eq!(get(&daemon, &request).await.code(), expected, "{request}");
    }
}
