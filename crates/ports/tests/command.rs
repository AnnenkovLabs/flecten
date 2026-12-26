use std::sync::Arc;

use fl_ports::{CommandInput, CommandTable, Handler, Page, is_session_id, reply};
use serde_json::{Value, json};

fn input(value: Value) -> CommandInput {
    CommandInput::parse(value).expect("a command")
}

fn message<T: std::fmt::Debug>(result: fl_base::Result<T>) -> String {
    result.expect_err("an error").to_string()
}

#[test]
fn needs_a_type() {
    for value in [json!([]), json!({}), json!({ "type": 5 })] {
        assert_eq!(
            message(CommandInput::parse(value)),
            "command needs a valid type"
        );
    }
    let made = CommandInput::new(
        "a.b",
        input(json!({ "type": "x", "requestId": "1", "clientId": "c" })).forwarded(),
    );
    assert_eq!(made.to_value(), json!({ "type": "a.b" }));
}

#[test]
fn reads_texts() {
    let command = input(
        json!({ "type": "x", "a": " hi ", "blank": " \u{feff}\n", "n": 1, "requestId": "7" }),
    );
    assert_eq!(command.required("a").expect("text"), " hi ");
    assert_eq!(message(command.required("blank")), "blank is required");
    assert_eq!(message(command.required("n")), "n is required");
    assert_eq!(
        message(command.required_or("gone", "Choose a file.")),
        "Choose a file."
    );
    assert_eq!(command.request_id(), Some("7"));
}

#[test]
fn limits_long_texts_in_utf16_units() {
    let command = input(
        json!({ "type": "x", "fits": "\u{1f600}".repeat(100_000), "long": "a".repeat(200_001) }),
    );
    assert!(command.text("fits").is_ok());
    assert_eq!(message(command.text("long")), "long is too long");
}

#[test]
fn reads_switches_and_numbers() {
    let command = input(
        json!({ "type": "x", "on": true, "null": null, "five": 5.0, "half": 0.5, "minus": -1 }),
    );
    assert!(command.flag("on").expect("a switch"));
    assert!(!command.flag("gone").expect("a switch"));
    assert_eq!(message(command.flag("null")), "null must be true or false");
    assert_eq!(command.count("five").expect("a number"), Some(5));
    assert_eq!(command.count("gone").expect("a number"), None);
    for key in ["half", "minus", "null", "on"] {
        assert_eq!(
            message(command.count(key)),
            format!("{key} must be a non-negative integer")
        );
    }
    let page = input(json!({ "type": "x", "limit": 3 }))
        .page()
        .expect("a page");
    assert_eq!(
        page,
        Page {
            limit: Some(3),
            offset: None
        }
    );
}

#[test]
fn reads_lists_and_headers() {
    let command = input(
        json!({ "type": "x", "list": ["a", 1, "b"], "map": { "A": "1", "B": 2 }, "text": "a" }),
    );
    assert_eq!(command.strings("list"), ["a", "b"]);
    assert!(command.strings("text").is_empty());
    let headers = command.headers("map").expect("an object");
    assert_eq!(
        headers.into_iter().collect::<Vec<_>>(),
        [("A".to_owned(), "1".to_owned())]
    );
    assert_eq!(command.headers("list"), None);
}

#[test]
fn checks_ids() {
    let command = input(json!({ "type": "x", "id": "a-B_9", "path": "../a", "null": null }));
    assert_eq!(command.optional_id("id").expect("an id"), Some("a-B_9"));
    assert_eq!(command.optional_id("gone").expect("no id"), None);
    for key in ["path", "null"] {
        assert_eq!(
            message(command.optional_id(key)),
            format!("{key} is invalid")
        );
    }
    assert!(!is_session_id(""));
    assert!(is_session_id(&"a".repeat(200)));
    assert!(!is_session_id(&"a".repeat(201)));
}

fn echo() -> Arc<dyn Handler> {
    Arc::new(|input: CommandInput| -> fl_base::BoxFuture<'static, _> {
        Box::pin(async move { reply(json!({ "kind": input.kind() })) })
    })
}

#[tokio::test]
async fn merges_tables() {
    let mut table = CommandTable::new();
    table.on("a", echo()).on("b", echo());
    let mut other = CommandTable::new();
    other.on("c", echo());
    table.merge(other.clone()).expect("new names");
    assert_eq!(table.names(), ["a", "b", "c"]);
    assert_eq!(
        message(table.merge(other)),
        "Two features answer the command \"c\"."
    );
    let answer = table
        .call(input(json!({ "type": "c" })))
        .await
        .expect("a reply")
        .expect("fields");
    assert_eq!(answer.get("kind"), Some(&json!("c")));
    assert_eq!(
        message(table.call(input(json!({ "type": "d" }))).await),
        "unknown command: d"
    );
    assert!(reply(json!(1)).is_err());
}
