//! What a thinking level sends to every known host and model. The fixture starts with named model
//! settings; a line with a host is followed by its requests.

use fl_base::json::stringify;
use serde_json::{Map, Value, json};

use crate::support::{
    Answer, Script, Setup, adapter, body, difference, lines, request, run, silent,
};

/// Fields that do not depend on the thinking level.
const OTHERS: [&str; 10] = [
    "model",
    "messages",
    "contents",
    "input",
    "instructions",
    "system",
    "stream",
    "stream_options",
    "store",
    "include",
];

fn text(row: &Value, at: usize) -> &str {
    row[at].as_str().expect("text")
}

/// The fields that thinking decides, and the beta header.
async fn thinking(host: &Value, settings: &Value, row: &Value) -> (Value, String) {
    let (model, effort, max_tokens) = (text(row, 0), text(row, 2), &row[3]);
    let mut own = json!({ "apiId": model });
    if let Some(named) = settings[text(row, 1)].as_object() {
        own.as_object_mut()
            .expect("an object")
            .extend(named.clone());
    }
    let mut config = host["config"].clone();
    config["models"] = json!({ model: own });
    let mut setup = Setup::new(config);
    setup.id = host["id"].as_str().expect("an id").to_owned();

    let mut fields = json!({ "model": model, "maxTokens": max_tokens });
    if !effort.is_empty() {
        fields["reasoning"] = effort.into();
    }
    if row[4] == 1 {
        fields["tools"] = json!([{
            "name": "read",
            "description": "Read a file",
            "parameters": {
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"],
                "additionalProperties": false,
            },
        }]);
        fields["toolChoice"] = "required".into();
        fields["unforcedMaxTokens"] = (max_tokens.as_u64().expect("a limit") + 1).into();
    }
    let fetch = Script::new([Answer::error(400, "no")]);
    run(&*adapter(&setup, fetch.clone(), silent()), request(fields)).await;
    let requests = fetch.requests();
    let sent = requests.first().expect("a request");
    let mut decided = Map::new();
    for (key, value) in body(sent) {
        let value = match key.as_str() {
            "tools" if value[0]["strict"] == true => true.into(),
            "tools" => continue,
            "max_tokens" if value == *max_tokens => continue,
            key if OTHERS.contains(&key) => continue,
            _ => value,
        };
        decided.insert(key, value);
    }
    let beta = sent.headers.get("anthropic-beta");
    let beta = beta.map(|value| value.to_str().expect("text").to_owned());
    (decided.into(), beta.unwrap_or_default())
}

#[tokio::test]
async fn levels() {
    let mut rows = lines(include_str!("fixtures/thinking.jsonl"));
    let settings = rows.next().expect("the settings");
    let mut host = Value::Null;
    let mut problems = Vec::new();
    for row in rows {
        if row.is_object() {
            host = row;
            continue;
        }
        let (fields, beta) = thinking(&host, &settings, &row).await;
        let expected = format!("{} {}", stringify(&row[5]), text(&row, 6));
        let actual = format!("{} {beta}", stringify(&fields));
        if let Some(problem) = difference(&expected, &actual) {
            let row = &row.as_array().expect("a row")[..5];
            problems.push(format!("{} {row:?}\n{problem}", host["id"]));
        }
    }
    let shown = problems.len().min(12);
    assert!(
        problems.is_empty(),
        "{} differ\n{}",
        problems.len(),
        problems[..shown].join("\n\n")
    );
}
