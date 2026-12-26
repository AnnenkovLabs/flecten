use fl_base::testing::temp_dir;
use fl_tools_fs::{notebook_edit_tool, read_tool};
use serde_json::json;

use crate::support::{context, put, run};

const NOTEBOOK: &str = "{\n \"cells\": [\n  {\n   \"cell_type\": \"code\",\n   \"id\": \"a\",\n   \"metadata\": {},\n   \"source\": [\n    \"x = 1\"\n   ],\n   \"outputs\": [\n    1.0\n   ],\n   \"execution_count\": 1\n  }\n ],\n \"metadata\": {},\n \"nbformat\": 4,\n \"nbformat_minor\": 5\n}\n";

#[tokio::test]
async fn cells_change_only_after_a_read_and_the_layout_stays() {
    let dir = temp_dir();
    put(&dir, "a.ipynb", NOTEBOOK);
    let context = context(&dir);
    let edit = notebook_edit_tool();
    let change = json!({"path": "a.ipynb", "cellId": "a", "mode": "replace", "source": "x = 2\n"});
    let unread = run(&edit, change.clone(), &context).await;
    assert!(!unread.ok);
    run(&read_tool(false), json!({"path": "a.ipynb"}), &context).await;
    let done = run(&edit, change, &context).await;
    assert_eq!(
        done.output,
        "a.ipynb: Replaced cell 1 (code, id a). Its old outputs are cleared."
    );
    let text = std::fs::read_to_string(dir.join("a.ipynb")).expect("the notebook");
    let expected = NOTEBOOK
        .replace("\"x = 1\"", "\"x = 2\\n\"")
        .replace("[\n    1.0\n   ]", "[]")
        .replace("\"execution_count\": 1", "\"execution_count\": null");
    assert_eq!(text, expected);
    let insert = json!({"path": "a.ipynb", "cellNumber": 0, "mode": "insert", "cellType": "markdown", "source": "# t"});
    assert!(run(&edit, insert, &context).await.ok);
    let gone = json!({"path": "a.ipynb", "cellNumber": 2, "mode": "delete"});
    let deleted = run(&edit, gone, &context).await;
    assert_eq!(deleted.output, "a.ipynb: Deleted cell 2 (code, id a).");
}
