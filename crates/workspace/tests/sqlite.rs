use fl_base::testing::temp_dir;
use fl_workspace::inspect_sqlite_file;
use rusqlite::Connection;
use serde_json::{Value, json};

#[tokio::test]
async fn reads_a_database_without_changing_it() {
    let folder = temp_dir();
    let db = Connection::open(folder.join("s.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT, big INTEGER, data BLOB);
         CREATE VIEW v AS SELECT name FROM users;
         INSERT INTO users VALUES (1, 'Alice', 9007199254740993, x'89504e47');
         INSERT INTO users VALUES (2, 'Bob%', NULL, NULL);",
    )
    .unwrap();
    drop(db);
    let ask = async |mut input: Value| {
        input["path"] = "s.sqlite".into();
        inspect_sqlite_file(folder.to_path_buf(), input)
            .await
            .map(|result| serde_json::to_value(result).unwrap())
    };
    let inspect = ask(json!({ "action": "inspect" })).await.unwrap();
    assert_eq!(inspect["objects"][0]["rowCount"], 2);
    assert_eq!(inspect["objects"][1]["type"], "view");

    let table = ask(json!({ "action": "table", "table": "users", "search": "alice" }))
        .await
        .unwrap();
    assert_eq!(table["totalRows"], 1);
    assert_eq!(table["rows"][0][2], "9007199254740993");
    assert_eq!(
        table["rows"][0][3],
        json!({ "type": "blob", "bytes": 4, "preview": "89 50 4e 47" })
    );
    let percent = ask(json!({ "action": "table", "table": "users", "search": "%" }))
        .await
        .unwrap();
    assert_eq!(percent["totalRows"], 1);

    let query = ask(
        json!({ "action": "query", "sql": "SELECT 1 AS a, 2 AS a; DROP TABLE users", "limit": 1 }),
    )
    .await
    .unwrap();
    assert_eq!(query["columns"], json!(["a", "a"]));
    assert_eq!(query["rows"], json!([[1, 2]]));
    assert!(
        ask(json!({ "action": "query", "sql": "DELETE FROM users" }))
            .await
            .is_err()
    );
    let wrong = ask(json!({ "action": "query", "sql": "SELECT gone FROM users" })).await;
    assert_eq!(wrong.unwrap_err().message, "no such column: gone");

    let missing = ask(json!({ "action": "table", "table": "x" }))
        .await
        .unwrap_err();
    assert_eq!(missing.message, "table or view not found: x");
    std::fs::write(
        folder.join("s.sqlite"),
        "This is a text, not a database.".repeat(200),
    )
    .unwrap();
    let broken = ask(json!({ "action": "table", "table": "x" }))
        .await
        .unwrap_err();
    assert_eq!(broken.message, "file is not a database");
}

#[tokio::test]
async fn rows_come_sorted_in_pages_and_a_long_query_is_cut() {
    let folder = temp_dir();
    let make = |path: &std::path::Path| Connection::open(path).unwrap();
    make(&folder.join("s.sqlite"))
        .execute_batch(
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT, email TEXT);
             CREATE VIEW active AS SELECT name FROM users WHERE email IS NOT NULL;
             CREATE INDEX by_name ON users(name);
             INSERT INTO users (name, email) VALUES ('Alice', 'a@x'), ('Bob', NULL), ('Charlie', 'c@x');",
        )
        .unwrap();
    let ask = async |path: &str, mut input: Value| {
        input["path"] = path.into();
        let shown = inspect_sqlite_file(folder.to_path_buf(), input).await;
        shown.map(|shown| serde_json::to_value(shown).unwrap())
    };
    let shown = ask("s.sqlite", json!({ "action": "inspect" }))
        .await
        .unwrap();
    let objects = shown["objects"].as_array().unwrap().iter();
    let objects: Vec<_> = objects
        .map(|one| json!([one["type"], one["name"], one["rowCount"]]))
        .collect();
    assert_eq!(
        json!(objects[..2]),
        json!([["table", "users", 3], ["view", "active", 2]])
    );
    assert_eq!(
        (&objects[2][0], &objects[2][1]),
        (&json!("index"), &json!("by_name"))
    );
    assert!(shown["pageSize"].as_u64().unwrap() > 0);

    let sorted = json!({ "action": "table", "table": "users", "limit": 2, "offset": 0, "orderBy": "name", "orderDir": "desc" });
    let shown = ask("s.sqlite", sorted).await.unwrap();
    assert_eq!(
        (&shown["totalRows"], &shown["rows"]),
        (&json!(3), &json!([[3, "Charlie", "c@x"], [2, "Bob", null]]))
    );
    let endless = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT i FROM n";
    let shown = ask(
        "s.sqlite",
        json!({ "action": "query", "sql": endless, "limit": 3 }),
    )
    .await
    .unwrap();
    assert_eq!(
        (&shown["rows"], &shown["truncated"]),
        (&json!([[1], [2], [3]]), &json!(true))
    );
    let shown = ask(
        "s.sqlite",
        json!({ "action": "query", "sql": "SELECT name FROM users WHERE id = 1" }),
    )
    .await;
    assert_eq!(shown.unwrap()["truncated"], false);

    let outside = temp_dir();
    make(&outside.join("ext.sqlite"))
        .execute_batch("CREATE TABLE t (id INTEGER)")
        .unwrap();
    assert!(
        ask("../ext.sqlite", json!({ "action": "inspect" }))
            .await
            .is_err()
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(outside.join("ext.sqlite"), folder.join("link.sqlite")).unwrap();
        let error = ask("link.sqlite", json!({ "action": "inspect" }))
            .await
            .unwrap_err();
        assert!(error.message.contains("outside"), "{}", error.message);
    }
}
