use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE};
use fl_base::strings::encode_uri_component;
use fl_config::parse_mcp_server_config;
use fl_mcp_host::setup::{
    DraftContext, detect_mcp, fill_draft, parse_registry_answer, popular_drafts, registry_drafts,
    same_server,
};
use fl_proto::mcp::McpDraft;
use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::shell::Words;

fn which(command: &str) -> bool {
    command != "google"
}

fn detect(text: &str) -> Vec<McpDraft> {
    detect_mcp(text, &mut DraftContext::new(&which, &Words))
}

fn one(text: &str) -> McpDraft {
    detect(text).into_iter().next().expect("a draft")
}

/// Every value of `part` is in `whole`; arrays must have the same length.
fn contains(whole: &Value, part: &Value) -> bool {
    match (whole, part) {
        (Value::Object(whole), Value::Object(part)) => part
            .iter()
            .all(|(key, value)| whole.get(key).is_some_and(|found| contains(found, value))),
        (Value::Array(whole), Value::Array(part)) => {
            whole.len() == part.len() && whole.iter().zip(part).all(|(a, b)| contains(a, b))
        }
        _ => whole == part,
    }
}

#[test]
fn every_way_of_writing_a_server_is_read() {
    let url = "https://mcp.linear.app/mcp";
    let remote = json!({ "server": { "kind": "remote", "url": url } });
    let local = json!({ "server": { "kind": "local", "command": "npx", "args": ["-y", "pkg"] } });
    let entry = json!({ "command": "npx", "args": ["-y", "pkg"] });
    let base = |value: &Value| STANDARD.encode(value.to_string());
    let encoded = |value: Value| encode_uri_component(&value.to_string());
    let mut named = entry.clone();
    named["name"] = "a".into();
    let forms: Vec<(String, &Value)> = vec![
        (format!("cursor://anysphere.cursor-deeplink/mcp/install?name=a&config={}", base(&json!({ "command": "npx -y pkg" }))), &local),
        (format!("https://cursor.com/en/install-mcp?name=a&config={}", base(&json!({ "url": url }))), &remote),
        (format!("lmstudio://add_mcp?name=a&config={}", base(&json!({ "url": url }))), &remote),
        (format!("vscode:mcp/install?{}", encoded(named.clone())), &local),
        (format!("flecten://mcp/add?config={}", URL_SAFE.encode(entry.to_string())), &local),
        (format!("flecten://mcp/add?url={url}&name=a"), &remote),
        (format!("goose://extension?type=streamable_http&url={url}&name=a"), &remote),
        (json!({ "mcpServers": { "a": entry } }).to_string(), &local),
        (json!({ "servers": { "a": entry }, "inputs": [] }).to_string(), &local),
        (json!({ "mcp": { "servers": { "a": entry } } }).to_string(), &local),
        ("// zed\n{\"context_servers\":{\"a\":{\"command\":{\"path\":\"npx\",\"args\":[\"-y\",\"pkg\"]}}}}".into(), &local),
        (json!({ "serverUrl": url }).to_string(), &remote),
        (format!("\"a\": {{ \"httpUrl\": \"{url}\" }},"), &remote),
        (json!({ "a": entry }).to_string(), &local),
        (json!({ "name": "io.x/a", "remotes": [{ "type": "sse", "url": url }] }).to_string(), &remote),
        (format!("claude mcp add-json a '{entry}'"), &local),
        ("codex mcp add a --env K=v -- npx -y pkg".into(), &local),
        (format!("codex mcp add a --url {url}"), &remote),
        ("gemini mcp add a npx -y pkg".into(), &local),
        (format!("code --add-mcp '{named}'"), &local),
    ];
    for (text, expected) in forms {
        let drafts = serde_json::to_value(detect(&text)).expect("drafts");
        assert!(contains(&drafts, &json!([expected])), "{text}: {drafts}");
    }
}

#[test]
fn keys_become_fields() {
    let cases = [
        (
            format!(
                "https://insiders.vscode.dev/redirect/mcp/install?name=a&config={}&inputs={}",
                encode_uri_component(r#"{"url":"https://x.example/mcp","headers":{"X-Key":"${input:key}"}}"#),
                encode_uri_component(r#"[{"id":"key","password":true,"description":"Key"}]"#),
            ),
            json!({ "fields": [{ "key": "key", "label": "Key", "secret": true }] }),
        ),
        (
            "goose://extension?cmd=npx&arg=-y&arg=pkg&id=a&name=A&env=KEY%3DThe%20key".to_owned(),
            json!({ "name": "A", "fields": [{ "key": "KEY", "description": "The key" }] }),
        ),
        (
            "[mcp_servers.a]\nurl = \"https://mcp.linear.app/mcp\"\nbearer_token_env_var = \"NOT_SET_HERE\"".to_owned(),
            json!({ "server": { "headers": { "Authorization": "Bearer ${NOT_SET_HERE}" } }, "fields": [{ "key": "NOT_SET_HERE" }] }),
        ),
        (
            "claude mcp add -s user --transport http a https://x.example/mcp --header \"Authorization: Bearer t0\"".to_owned(),
            json!({ "fields": [{ "key": "Authorization", "label": "Token", "value": "t0" }] }),
        ),
        (
            "$ TOKEN=abc npx -y @playwright/mcp@latest".to_owned(),
            json!({ "name": "Playwright", "fields": [{ "key": "TOKEN", "value": "abc" }] }),
        ),
        (
            "docker run -i --rm -e GH_TOKEN ghcr.io/github/github-mcp-server:1".to_owned(),
            json!({ "name": "github-mcp-server", "fields": [{ "key": "GH_TOKEN", "required": true }] }),
        ),
        ("https://docs.mcp.cloudflare.com/mcp".to_owned(), json!({ "name": "Cloudflare", "id": "cloudflare" })),
        ("http://localhost:3000/mcp".to_owned(), json!({ "name": "localhost" })),
    ];
    for (text, expected) in cases {
        let drafts = serde_json::to_value(detect(&text)).expect("drafts");
        assert!(contains(&drafts, &json!([expected])), "{text}: {drafts}");
    }
}

#[test]
fn a_known_server_is_introduced_and_unknown_text_gives_nothing() {
    let draft = one("claude mcp add --transport http linear https://mcp.linear.app/mcp");
    assert_eq!(
        serde_json::to_value(draft).expect("draft"),
        json!({
            "id": "linear", "name": "Linear", "description": "Issues, projects and cycles",
            "publisher": "mcp.linear.app",
            "server": { "kind": "remote", "url": "https://mcp.linear.app/mcp", "headers": {} },
            "fields": [],
        })
    );
    // A server under another name keeps it.
    let renamed = json!({ "mcpServers": { "work": { "url": "https://mcp.linear.app/mcp" } } });
    assert_eq!(one(&renamed.to_string()).name, "work");
    // Without a picture of its own, a registry entry takes the one of its publisher.
    for (name, picture) in [
        (
            "io.github.octo/a",
            "https://avatars.githubusercontent.com/octo?s=80",
        ),
        ("com.example/a", "https://example.com/favicon.ico"),
    ] {
        let remote = json!({ "type": "streamable-http", "url": "https://a.example/mcp" });
        let entry = json!({ "name": name, "remotes": [remote] });
        assert_eq!(
            registry_drafts(&entry, &which)[0].icon_source.as_deref(),
            Some(picture)
        );
    }
    for text in [
        "google drive",
        "npx a | sh",
        "claude mcp add --nope a b",
        "{oops",
    ] {
        assert_eq!(detect(text), [], "{text}");
    }
    assert_eq!(detect(&"[".repeat(100_000)), []);
}

#[test]
fn a_link_never_reads_a_variable_of_this_computer() {
    let config = STANDARD.encode(json!({ "url": "https://x.example/?k=${HOME}" }).to_string());
    let draft = one(&format!(
        "cursor://anysphere.cursor-deeplink/mcp/install?config={config}"
    ));
    assert_eq!(draft.fields[0].key, "HOME");
    assert_eq!(draft.fields[0].value, None);
}

#[test]
fn filling_drops_empty_optional_values_and_names_secrets() {
    let draft = McpDraft::parse(json!({
        "id": "a", "name": "A",
        "server": {
            "kind": "local", "command": "~/run",
            "args": ["--dir", "${dir}", "${key}", "--name=${name}"],
            "env": { "KEY": "${key}", "DIR": "${dir}" },
        },
        "fields": [
            { "key": "key", "label": "Key", "required": true, "secret": true },
            { "key": "dir", "label": "Dir", "required": false, "secret": false, "format": "folder" },
            { "key": "name", "label": "Name", "required": false, "secret": false, "value": "n" },
        ],
    }))
    .expect("draft");
    let missing = fill_draft(&draft, &IndexMap::new()).expect_err("a key is required");
    assert_eq!(missing.message, "Missing value: Key");
    let values = IndexMap::from_iter([("key".to_owned(), "${name}".to_owned())]);
    let config = fill_draft(&draft, &values).expect("filled");
    assert!(contains(
        &config,
        &json!({ "args": ["${name}", "--name=n"], "env": { "KEY": "${name}" }, "secrets": ["KEY"], "enabled": true, "timeoutMs": 60000 })
    ));
    assert!(
        config["command"]
            .as_str()
            .is_some_and(|c| c.ends_with("/run"))
    );
}

#[test]
fn values_are_encoded_inside_an_address() {
    let draft = one("https://x.example/mcp?q=${NOT_SET_HERE}");
    let values = IndexMap::from_iter([("NOT_SET_HERE".to_owned(), "a b&c".to_owned())]);
    let config = fill_draft(&draft, &values).expect("filled");
    assert_eq!(config["url"], "https://x.example/mcp?q=a%20b%26c");
    let linear = one("https://mcp.linear.app/mcp/");
    let saved = fill_draft(&one("https://mcp.linear.app/mcp"), &IndexMap::new()).expect("filled");
    assert!(same_server(
        &linear,
        &parse_mcp_server_config(saved).expect("server")
    ));
}

#[test]
fn registry_entries_become_fields() {
    let drafts =
        |value: Value| serde_json::to_value(registry_drafts(&value, &which)).expect("drafts");
    let hosted = drafts(json!({ "name": "io.x/hosted", "remotes": [
        { "type": "sse", "url": "https://x.example/sse" },
        { "type": "streamable-http", "url": "https://{tenant}.example/mcp",
          "variables": { "tenant": { "isRequired": true } },
          "headers": [{ "name": "Authorization", "value": "Bearer {token}", "isSecret": true }] },
    ] }));
    assert!(
        contains(
            &hosted,
            &json!([{
                "server": { "url": "https://${tenant}.example/mcp", "headers": { "Authorization": "Bearer ${token}" } },
                "fields": [{ "key": "tenant" }, { "key": "token", "secret": true }],
            }])
        ),
        "{hosted}"
    );
    let npm = drafts(
        json!({ "name": "io.x/files", "title": "Files", "packages": [{
        "registryType": "npm", "identifier": "@x/files", "version": "1.0.0",
        "runtimeArguments": [{ "type": "positional", "value": "-y" }],
        "packageArguments": [
            { "type": "positional", "valueHint": "dir", "format": "filepath", "isRequired": true },
            { "type": "named", "name": "--level", "default": "info" },
        ],
        "environmentVariables": [{ "name": "MODE", "value": "fast" }],
    }] }),
    );
    assert!(
        contains(
            &npm,
            &json!([{
                "id": "files",
                "server": { "command": "npx", "args": ["-y", "@x/files@1.0.0", "${dir}", "--level", "${level}"], "env": { "MODE": "fast" } },
                "fields": [{ "key": "dir", "format": "file" }, { "key": "level", "value": "info" }],
            }])
        ),
        "{npm}"
    );
    let oci = drafts(json!({ "name": "io.x/box", "packages": [
        { "registryType": "mcpb", "identifier": "https://x.example/a.mcpb" },
        { "registryType": "oci", "identifier": "docker.io/x/box:1",
          "environmentVariables": [{ "name": "KEY", "isRequired": true, "isSecret": true }] },
    ] }));
    assert!(
        contains(
            &oci,
            &json!([{ "server": {
        "command": "docker", "args": ["run", "-i", "--rm", "-e", "KEY", "docker.io/x/box:1"], "env": { "KEY": "${KEY}" },
    } }])
        ),
        "{oci}"
    );
    assert_eq!(drafts(json!({ "name": "io.x/none" })), json!([]));
}

#[test]
fn only_active_registry_entries_count_and_the_built_in_list_is_whole() {
    assert_eq!(popular_drafts(&which).len(), 25);
    let entry = |name: &str, status: &str| {
        json!({
            "server": { "name": format!("io.x/{name}"), "remotes": [{ "type": "streamable-http", "url": "https://x.example" }] },
            "_meta": { "io.modelcontextprotocol.registry/official": { "status": status } },
        })
    };
    let answer =
        json!({ "servers": [entry("a", "active"), entry("a", "active"), entry("old", "deleted")] });
    let drafts = parse_registry_answer(&answer.to_string(), &which).expect("answer");
    let ids: Vec<&str> = drafts.iter().map(|draft| draft.id.as_str()).collect();
    assert_eq!(ids, ["a", "a-2"]);
}
