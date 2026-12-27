//! What a provider sees, what its answer may do and what a tool gets.

use std::sync::Arc;

use fl_base::Result;
use fl_events::message::{AssistantMessage, ImagePart, Message, ToolMessage, UserMessage};
use fl_events::provider::{ModelEvent, ModelRequest, StopReason, ToolChoice, ToolSchema};
use fl_events::tool::ToolCall;
use fl_policy::Protection;
use fl_ports::{OutputChannel, ProviderProtection};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};

const SECRET: &str = "fixture-private-value-with-no-vendor-prefix";

fn protection() -> Protection {
    Protection::new(&json!({ "providers": { "relay": { "apiKey": SECRET } } }))
}

fn tag(protection: &Protection, secret: &str) -> String {
    protection.vault().seed(&[secret.into()]);
    protection.vault().protect_text(secret)
}

fn request() -> ModelRequest {
    let parameters = json!({ "type": "object" })
        .as_object()
        .cloned()
        .unwrap()
        .into();
    let read = ToolSchema {
        name: "read".into(),
        description: "Read".into(),
        parameters,
        defer_loading: None,
    };
    ModelRequest {
        model: "model".into(),
        system: "system".into(),
        tools: Arc::new(vec![read]),
        max_tokens: 100,
        ..ModelRequest::default()
    }
}

#[test]
fn a_request_carries_tags_and_the_note_about_them() {
    let protection = protection();
    let short = "read";
    protection.vault().seed(&[short.into()]);
    let call = ToolCall {
        id: "call-read".into(),
        name: "read".into(),
        args: json!({ "path": SECRET }),
        extra_content: None,
    };
    let image = ImagePart {
        media_type: "image/png".into(),
        inline: None,
        path: None,
        data: format!("AAAA{short}").into(),
        name: Some(format!("{SECRET}.png")),
        at_seconds: None,
        estimated_tokens: None,
    };
    let messages = vec![
        Message::from(UserMessage {
            content: "PASSWORD=opaque-of-the-user".into(),
            images: Some(vec![image]),
            ..UserMessage::default()
        }),
        Message::from(AssistantMessage {
            content: "it is opaque-of-the-user".into(),
            reasoning: SECRET.into(),
            tool_calls: vec![call],
            provider_data: Some(json!({ "thinking": SECRET })),
            ..AssistantMessage::default()
        }),
        Message::from(ToolMessage {
            tool_call_id: "call-read".into(),
            name: "read".into(),
            content: format!("{SECRET}\n"),
            ..ToolMessage::default()
        }),
    ];
    let original = ModelRequest {
        messages: Arc::new(messages),
        ..request()
    };
    let protected = protection.request(original.clone());
    let text = serde_json::to_string(&protected).unwrap();
    assert!(
        !text.contains(SECRET) && !text.contains("opaque-of-the-user"),
        "{text}"
    );
    assert!(
        protected
            .system
            .starts_with("system\n\n## Protected provider")
    );
    // Names, ids and bytes stay, even when a secret looks like them.
    assert_eq!(protected.tools[0].name, "read");
    let answer = protected.messages[1].as_assistant().unwrap();
    assert_eq!(
        (
            answer.tool_calls[0].id.as_str(),
            answer.tool_calls[0].name.as_str()
        ),
        ("call-read", "read")
    );
    let image = &protected.messages[0]
        .as_user()
        .unwrap()
        .images
        .as_ref()
        .unwrap()[0];
    assert_eq!(&*image.data, "AAAAread");
    assert_eq!(original.messages[2].content(), format!("{SECRET}\n"));
}

async fn answer(request: &ModelRequest, events: Vec<ModelEvent>) -> Vec<Result<ModelEvent>> {
    let source = stream::iter(events.into_iter().map(Ok)).boxed();
    protection().events(source, request).collect().await
}

fn call(id: &str, name: &str, args: Value) -> ModelEvent {
    ModelEvent::ToolCall {
        id: id.into(),
        name: name.into(),
        args,
        extra_content: None,
    }
}

fn done(reason: StopReason) -> ModelEvent {
    ModelEvent::Done {
        reason,
        response: None,
    }
}

fn text(delta: &str) -> ModelEvent {
    ModelEvent::Text {
        delta: delta.into(),
    }
}

#[tokio::test]
async fn undeclared_repeated_and_unfinished_calls_never_reach_the_agent() {
    let read = |id: &str| call(id, "read", json!({ "path": "a" }));
    let progress = |size| ModelEvent::ToolCallProgress {
        index: 0,
        name: None,
        delta: Some("x".repeat(size)),
    };
    let none = ModelRequest {
        tool_choice: Some(ToolChoice::None),
        ..request()
    };
    let many = (0..129).map(|index| read(&index.to_string())).collect();
    let end = || done(StopReason::ToolUse);
    for (request, events, reason) in [
        (
            request(),
            vec![call("x", "bash", json!({})), end()],
            "Provider returned an undeclared tool call",
        ),
        (
            none,
            vec![read("x"), end()],
            "Provider returned an undeclared tool call",
        ),
        (
            request(),
            vec![read("x"), read("x"), end()],
            "Provider reused a tool call ID",
        ),
        (
            request(),
            vec![read(""), end()],
            "Provider reused a tool call ID",
        ),
        (
            request(),
            vec![read("x")],
            "Protected provider response ended without completion",
        ),
        (
            request(),
            vec![read("x"), done(StopReason::End)],
            "Provider did not complete its tool calls",
        ),
        (
            request(),
            vec![progress(1_048_577), end()],
            "Provider tool arguments exceed the limit",
        ),
        (request(), many, "Provider tool arguments exceed the limit"),
        (
            request(),
            vec![done(StopReason::End), text("x")],
            "Provider sent data after its terminal event",
        ),
        (
            request(),
            vec![text(&"x".repeat(16_777_217))],
            "Provider text exceeds the inspection limit",
        ),
    ] {
        let mut delivered = answer(&request, events).await;
        let error = delivered.pop().unwrap().unwrap_err();
        assert_eq!(error.message, format!("Provider protection: {reason}"));
        assert!(
            delivered
                .iter()
                .all(|event| !matches!(event, Ok(ModelEvent::ToolCall { .. }) | Err(_)))
        );
    }
}

#[tokio::test]
async fn a_finished_answer_comes_whole_and_in_order() {
    let split = [
        text("PASSWORD=unseen-private-"),
        text("value-in-two-pieces"),
    ];
    let events = [
        vec![ModelEvent::ProviderData {
            data: json!({ "echoed": "unseen-private-value-in-two-pieces" }),
        }],
        vec![call(
            "x",
            "read",
            json!({ "path": "unseen-private-value-in-two-pieces" }),
        )],
        split.to_vec(),
        vec![ModelEvent::Reasoning {
            delta: "unseen-private-value-in-two-pieces".into(),
        }],
        vec![ModelEvent::Route {
            provider: "relay".into(),
            model: "other".into(),
            reason: format!("bad key {SECRET}"),
        }],
        vec![done(StopReason::ToolUse)],
    ];
    let delivered = answer(&request(), events.concat()).await;
    let delivered: Vec<_> = delivered.into_iter().map(Result::unwrap).collect();
    let sent = serde_json::to_string(&delivered).unwrap();
    assert!(
        !sent.contains("unseen-private-value") && !sent.contains(SECRET),
        "{sent}"
    );
    let kinds: Vec<_> = delivered
        .iter()
        .map(|event| {
            serde_json::to_value(event).unwrap()["type"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "route",
            "reasoning",
            "text",
            "provider_data",
            "tool_call",
            "done"
        ]
    );
}

#[test]
fn a_program_gets_only_secrets_that_are_safe_in_a_shell_word() {
    let protection = protection();
    let safe = "opaque_credential-123.456/path:one@host%2F+=,end";
    let marked = tag(&protection, safe);
    for tool in [
        "bash",
        "terminal",
        "jobs",
        "web_fetch",
        "mcp_service_action",
    ] {
        let args = json!({ "command": format!("printf '%s' '{marked}' && echo \"$X\""), "nested": [marked] });
        let expected =
            json!({ "command": format!("printf '%s' '{safe}' && echo \"$X\""), "nested": [safe] });
        assert_eq!(
            protection.try_restore_arguments(tool, args).unwrap(),
            expected
        );
    }
    for secret in [
        "opaque'credential",
        "opaque\"credential",
        "opaque$(printf injected)",
        "opaque`id`",
        "opaque\ncommand",
        "opaque\rcommand",
        "opaque credential",
        "opaque;command",
        "opaqueпароль",
    ] {
        let args = json!({ "nested": { "source": format!("x {}", tag(&protection, secret)) } });
        let error = protection
            .try_restore_arguments("bash", args.clone())
            .unwrap_err();
        assert!(
            error
                .message
                .contains("Use an env/file or an encoded representation")
        );
        assert_eq!(protection.restore_arguments("bash", args.clone()), args);
        // A file takes any bytes.
        let restored = protection.try_restore_arguments("write", args).unwrap();
        assert_eq!(
            restored,
            json!({ "nested": { "source": format!("x {secret}") } })
        );
    }
}

#[test]
fn text_for_another_model_keeps_its_tags() {
    let protection = protection();
    let tag = tag(&protection, "sensitive value with shell $syntax");
    let args = json!({ "prompt": format!("retain {tag}"), "nested": [{ tag.as_str(): tag }] });
    for tool in [
        "task",
        "worker",
        "memory",
        "context",
        "todo",
        "ask",
        "ask_talker",
        "done",
    ] {
        assert_eq!(
            protection
                .try_restore_arguments(tool, args.clone())
                .unwrap(),
            args
        );
    }
    for tool in ["write", "bash", "task", "mcp_unknown"] {
        let refuse = |text| {
            protection
                .try_restore_arguments(tool, json!({ "value": text }))
                .unwrap_err()
        };
        assert_eq!(
            refuse("[[secret_unknown]]").message,
            "Unknown provider secret tag"
        );
        assert!(refuse("[[secret_incomplete").message.contains("incomplete"));
    }
}

#[test]
fn output_is_held_until_whole_secrets_are_found_in_every_pipe() {
    let protection = protection();
    let npm = format!("npm_{}", "a".repeat(36));
    let mut guard = protection.output_guard();
    guard.push(&format!("ordinary\n{}", &npm[..12]), OutputChannel::Stdout);
    guard.push("copied unknown-opaque-password\n", OutputChannel::Stderr);
    guard.push(
        &format!("{}\n\u{1b}[31mred\u{1b}[0m\n", &npm[12..]),
        OutputChannel::Stdout,
    );
    guard.push(
        "DATABASE_PASSWORD=unknown-opaque-password\n",
        OutputChannel::Stderr,
    );
    let output = guard.finish();
    assert!(
        !output.contains(&npm) && !output.contains("unknown-opaque-password"),
        "{output}"
    );
    assert!(output.starts_with("ordinary\n[[secret_"));
    assert!(output.contains("\nred\ncopied [[secret_"));
    guard.push("late", OutputChannel::Stdout);
    assert_eq!(guard.finish(), "");
}

#[test]
fn output_past_the_limit_is_dropped_whole() {
    let mut guard = protection().output_guard();
    guard.push(
        "-----BEGIN PRIVATE KEY-----\nprivate-prefix\n",
        OutputChannel::Stdout,
    );
    guard.push(&"x".repeat(2 * 1024 * 1024), OutputChannel::Stdout);
    guard.push("late\n", OutputChannel::Stderr);
    let note =
        "[Provider protection: output exceeded the 2 MiB inspection limit and was suppressed.]\n";
    assert_eq!(guard.finish(), note);
}
