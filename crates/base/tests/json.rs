use fl_base::json::{
    flatten_root_object, js_f64, js_number, parse, parse_model_json, parse_tool_args, stringify,
    stringify_pretty, to_fixed, unwrap_tool_object,
};
use serde_json::{Value, json};

#[test]
fn numbers_look_like_those_of_javascript() {
    let cases = [
        (0.0, "0"),
        (-0.0, "0"),
        (1.0, "1"),
        (-1.5, "-1.5"),
        (1e21, "1e+21"),
        (1e20, "100000000000000000000"),
        (1e-6, "0.000001"),
        (1.5e-7, "1.5e-7"),
        (0.1 + 0.2, "0.30000000000000004"),
        (5e-324, "5e-324"),
        // Two texts of this length are equally close: the even digit wins.
        (17_466_194_305_122.063, "17466194305122.062"),
    ];
    for (value, text) in cases {
        assert_eq!(js_number(value), text);
        assert_eq!(stringify(&Value::from(value)), text);
    }
    assert_eq!(to_fixed(1.25, 1), "1.3");
    assert_eq!(to_fixed(-0.125, 2), "-0.13");
    assert_eq!(to_fixed(1.005, 2), "1.00");
}

#[test]
fn a_float_field_serializes_like_javascript() {
    #[derive(serde::Serialize)]
    struct Cost(#[serde(serialize_with = "js_f64")] f64);
    let text = |value| serde_json::to_string(&Cost(value)).unwrap();
    assert_eq!(
        [2.0, 0.25, 1e21, 1e-7, f64::NAN].map(text),
        ["2", "0.25", "1e+21", "1e-7", "null"]
    );
}

#[test]
fn objects_keep_their_order_after_array_indexes() {
    let value = parse(r#"{"b":1,"10":2,"a":"é\u0001\"","2":[],"01":{}}"#).unwrap();
    assert_eq!(
        stringify(&value),
        r#"{"2":[],"10":2,"b":1,"a":"é\u0001\"","01":{}}"#
    );
    let value = json!({ "a": [1, { "b": null }], "c": [], "d": {} });
    let pretty = "{\n  \"a\": [\n    1,\n    {\n      \"b\": null\n    }\n  ],\n  \"c\": [],\n  \"d\": {}\n}";
    assert_eq!(stringify_pretty(&value), pretty);
}

#[test]
fn half_of_a_surrogate_pair_does_not_make_json_unreadable() {
    let value = parse(r#"{"a":"x\ud83d","b":"\ud83d\ude00","c":"\\ud83d","d":"\ude00y"}"#).unwrap();
    assert_eq!(
        value,
        json!({ "a": "x\u{fffd}", "b": "😀", "c": "\\ud83d", "d": "\u{fffd}y" })
    );
    assert!(parse(r#"{"a":"\ud83d"#).is_err());
}

#[test]
fn tool_arguments_are_repaired_only_as_far_as_they_are_clear() {
    let args = |text: &str, allow| parse_tool_args(Value::from(text), allow);
    assert_eq!(args(r#" {"a":1} "#, false), json!({ "a": 1 }));
    assert_eq!(
        args("{\"a\":\"x\n\ty\u{1}\"}", false),
        json!({ "a": "x\n\ty\u{1}" })
    );
    assert_eq!(args(r#""{\"a\":1}""#, false), json!({ "a": 1 }));
    assert_eq!(args(r#"{"path": "a.ts""#, true), json!({ "path": "a.ts" }));
    assert_eq!(args(r#"{"path": "a.t"#, true), json!({ "path": "a.t" }));
    assert_eq!(
        args(r#"{"path": "a.ts", "text"#, true),
        json!({ "path": "a.ts", "text": "" })
    );
    for text in [r#"{"path": "a.ts""#, "", "src/a.ts", "null"] {
        assert_eq!(args(text, false), Value::from(text));
    }
    assert_eq!(unwrap_tool_object(json!([{ "a": 1 }])), json!({ "a": 1 }));
    assert_eq!(unwrap_tool_object(json!([{}, {}])), json!([{}, {}]));
}

#[test]
fn a_model_may_wrap_its_json_in_one_code_block() {
    for text in [
        "{\"a\":1}\n",
        "\n```json\n{\"a\":\n1}\n```\n",
        "~~~~\n{\"a\":1}\n~~~~",
        "```\n{\"a\":1}",
    ] {
        assert_eq!(parse_model_json(text).unwrap(), json!({ "a": 1 }));
    }
    for text in [
        "Here:\n```json\n{}\n```",
        "```js\n{}\n```",
        "```\n{}\n```\nDone",
        "```\n{}\n```\n```\n{}\n```",
    ] {
        assert!(parse_model_json(text).is_err(), "{text}");
    }
}

#[test]
fn a_union_of_objects_becomes_one_object() {
    let schema = json!({
        "description": "Edit",
        "oneOf": [
            { "$ref": "#/$defs/add" },
            { "type": "object", "properties": { "kind": { "const": "remove" }, "id": { "type": "number" } }, "required": ["kind", "id"] },
            { "type": "null" }
        ],
        "$defs": { "add": { "type": "object", "properties": { "kind": { "const": "add" }, "id": { "type": "string" } }, "required": ["id", "kind"], "additionalProperties": false } }
    });
    let flat = flatten_root_object(schema.as_object().unwrap(), None);
    let expected = json!({
        "description": "Edit",
        "$defs": schema["$defs"],
        "type": "object",
        "properties": {
            "kind": { "type": "string", "enum": ["add", "remove"] },
            "id": { "anyOf": [{ "type": "string" }, { "type": "number" }] }
        },
        "required": ["id", "kind"]
    });
    assert_eq!(stringify(&Value::Object(flat)), stringify(&expected));
}

#[test]
fn a_schema_that_cannot_be_flattened_stays_as_it_is() {
    let node = json!({ "anyOf": [{ "$ref": "#/$defs/node" }, { "$ref": "#/$defs/node" }] });
    let endless = json!({ "anyOf": node["anyOf"], "$defs": { "node": node } });
    let choice = json!({ "anyOf": [
        { "type": "object", "properties": { "a": {} } }, { "type": "object", "properties": { "b": {} } }
    ] });
    let explosive = json!({ "allOf": vec![choice; 40] });
    let text = json!({ "anyOf": [{ "type": "string" }, { "type": "object" }] });
    for schema in [endless, explosive, text] {
        let schema = schema.as_object().unwrap();
        assert_eq!(flatten_root_object(schema, None), *schema);
    }
}

#[test]
fn a_refusal_names_the_path_of_the_fault() {
    #[derive(Debug, serde::Deserialize)]
    struct Leader {
        #[allow(dead_code)]
        id: String,
    }
    #[derive(Debug, serde::Deserialize)]
    #[allow(dead_code)]
    struct Command {
        leader: Leader,
        chats: Vec<Leader>,
        cursor: Option<u32>,
    }
    let read = |value| fl_base::json::read::<Command>(value).map_err(|issue| issue.to_string());
    let missing = read(json!({ "leader": {}, "chats": [] })).unwrap_err();
    assert_eq!(missing, "leader: missing field `id`");
    let nested = read(json!({ "leader": { "id": "a" }, "chats": [{ "id": "b" }, { "id": 1 }] }));
    assert_eq!(
        nested.unwrap_err(),
        "chats.1.id: invalid type: integer `1`, expected a string"
    );
    let whole = read(json!("text")).unwrap_err();
    assert!(whole.starts_with("invalid type"), "{whole}");
    let cursor = read(json!({ "leader": { "id": "a" }, "chats": [], "cursor": 2.0 }));
    assert_eq!(cursor.unwrap().cursor, Some(2));
}

/// `read` has a deserializer of its own; it takes the same values as that of serde_json.
#[test]
fn values_become_types_as_serde_json_reads_them() {
    use std::collections::BTreeMap;

    #[derive(Debug, PartialEq, serde::Deserialize)]
    struct Id(String);
    #[derive(Debug, PartialEq, serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    enum Shape {
        Empty,
        Name(Id),
        Pair(i8, f64),
        Named { a: Option<bool> },
    }
    #[derive(Debug, PartialEq, serde::Deserialize)]
    #[serde(tag = "type", rename_all = "camelCase")]
    enum Tagged {
        One { shape: Shape },
        Two(BTreeMap<Id2, Shape>),
    }
    #[derive(Debug, PartialEq, Eq, PartialOrd, Ord, serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    enum Id2 {
        X,
    }
    #[derive(Debug, PartialEq, serde::Deserialize)]
    #[serde(untagged)]
    enum Any {
        Tagged(Tagged),
        Shape(Shape),
        Keys(BTreeMap<Id2, u16>),
        Items(Vec<Any>),
        Unit(()),
        Raw(Value),
    }
    #[derive(Debug, PartialEq, serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Whole {
        any: Any,
        #[serde(default)]
        shape: Option<Shape>,
        #[serde(default)]
        bytes: (u8, char),
        #[serde(default)]
        keys: BTreeMap<Id2, Shape>,
    }
    let values = [
        json!({ "any": { "type": "one", "shape": "empty" } }),
        json!({ "any": { "type": "two", "x": { "name": "n" } }, "shape": null }),
        json!({ "any": [{ "x": 3 }, null, "empty", { "pair": [1, 2] }, 1.5] }),
        json!({ "any": 1, "shape": { "named": { "a": true } }, "bytes": [255, "y"] }),
        json!({ "any": 1, "shape": { "named": { "a": 1 } } }),
        json!({ "any": 1, "shape": { "pair": [300, 1] } }),
        json!({ "any": 1, "shape": { "pair": [1, 1, 1] } }),
        json!({ "any": 1, "shape": { "pair": [1] } }),
        json!({ "any": 1, "shape": "name" }),
        json!({ "any": 1, "shape": { "empty": 1 } }),
        json!({ "any": 1, "shape": { "empty": null, "name": "a" } }),
        json!({ "any": 1, "shape": 1.5 }),
        json!({ "any": 1, "shape": "other" }),
        json!({ "any": 1, "bytes": [-1, "y"] }),
        json!({ "any": 1, "bytes": [1, "yy"] }),
        json!({ "any": 1, "keys": { "x": "empty" } }),
        json!({ "any": 1, "keys": { "y": "empty" } }),
        json!({ "any": 1, "keys": [] }),
        json!({ "any": 1, "more": 1 }),
        json!({ "shape": null }),
        json!([1, "empty", [1, "a"], {}]),
        json!(null),
    ];
    for value in values {
        let expected = serde_json::from_value::<Whole>(value.clone());
        let read = fl_base::json::from_value::<Whole>(value.clone());
        assert_eq!(
            read.map_err(|error| error.to_string()),
            expected.map_err(|error| error.to_string()),
            "{value}"
        );
    }
}
