//! Where a change lands when the model names its place only roughly.

use fl_base::testing::temp_dir;
use serde_json::json;

use crate::support::{context, edit, patch, seen, text};

const CLASSES: &str = "class Alpha {\n  value() {\n    return 1;\n  }\n}\n\nclass Beta {\n  value() {\n    return 1;\n  }\n}\n";
const NESTED: &str = "class First:\n    def run(self):\n        return 'a'\n\nclass Second:\n    def run(self):\n        return 'a'\n\nfooter = 1\n";
const SHIFTED: &str = "export function calc() {  \n    const base = 10;\n    return base;\n}\n";

#[tokio::test]
async fn hunks_find_their_place_by_anchors_ranges_and_indentation() {
    let cases = [
        (
            CLASSES,
            "@@ class Beta {\n   value() {\n-    return 1;\n+    return 2;\n   }",
            CLASSES.replacen(
                "Beta {\n  value() {\n    return 1;",
                "Beta {\n  value() {\n    return 2;",
                1,
            ),
        ),
        // Two anchors in a row, one of them behind the range of a unified diff, and an end mark.
        (
            NESTED,
            "@@ class Second:\n@@ -6,2 +6,2 @@ def run(self):\n-        return 'a'\n+        return 'b'\n@@\n-footer = 1\n+footer = 2\n*** End of File",
            NESTED
                .replacen(
                    "Second:\n    def run(self):\n        return 'a'",
                    "Second:\n    def run(self):\n        return 'b'",
                    1,
                )
                .replace("footer = 1", "footer = 2"),
        ),
        // The place in two hunks of its own instead of one anchor.
        (
            CLASSES,
            "@@\n class Beta {\n@@\n   value() {\n-    return 1;\n+    return 2;\n   }",
            CLASSES.replacen(
                "Beta {\n  value() {\n    return 1;",
                "Beta {\n  value() {\n    return 2;",
                1,
            ),
        ),
        (
            SHIFTED,
            "@@\n   const base = 10;\n-  return base;\n+  return base + 5;",
            SHIFTED.replace("return base;", "return base + 5;"),
        ),
    ];
    for (body, hunks, expected) in cases {
        let dir = temp_dir();
        let context = context(&dir);
        seen(&context, "f.txt", body);
        let done = patch(&context, &format!("*** Update File: f.txt\n{hunks}")).await;
        assert!(done.ok, "{hunks}: {:?}", done.error);
        assert_eq!(text(&context, "f.txt"), expected);
    }
}

#[tokio::test]
async fn an_edit_takes_the_indentation_and_the_line_ends_of_the_file() {
    let source = "export function compute(x: number) {\n    if (x > 0) {\n        return x * 2;\n    }\n    return 0;\n}\n";
    let quotes = "say \u{201c}hello\u{201d}  \nnext line\n";
    let cases = [
        (
            source,
            "  if (x > 0) {\n      return x * 2;\n  }",
            "  if (x > 0) {\n      return x * 3;\n  }",
            source.replace("x * 2", "x * 3"),
            "indentation aligned",
        ),
        (
            quotes,
            "say \"hello\"",
            "say \"world\"",
            "say \"world\"  \nnext line\n".to_owned(),
            "",
        ),
    ];
    for (body, old, new, expected, said) in cases {
        let dir = temp_dir();
        let context = context(&dir);
        seen(&context, "f.txt", body);
        let args = json!({ "path": "f.txt", "oldString": old, "newString": new });
        let done = edit(&context, args).await;
        assert!(done.ok && done.output.contains(said), "{done:?}");
        assert_eq!(text(&context, "f.txt"), expected);
    }
}

#[tokio::test]
async fn an_edit_that_fits_two_places_or_an_older_file_changes_nothing() {
    let dir = temp_dir();
    let context = context(&dir);
    let twice = "function a() {\n    return computeValue();\n}\nfunction b() {\n    return computeValue();\n}\n";
    seen(&context, "dup.ts", twice);
    let args = json!({ "path": "dup.ts", "oldString": "  return computeValue();", "newString": "  return 0;" });
    assert!(!edit(&context, args).await.ok);
    assert_eq!(text(&context, "dup.ts"), twice);

    let spaced = "function a() {\n  const x  =  1;\n  return x;\n}\nfunction b() {\n  const x   =   1;\n  return x;\n}\n";
    seen(&context, "spaced.ts", spaced);
    let args = json!({ "path": "spaced.ts", "oldString": "const x = 1;\n  return x;", "newString": "return 0;" });
    let refused = edit(&context, args).await.error.expect("an error");
    assert!(refused.contains("matches 2 places"), "{refused}");
    assert_eq!(text(&context, "spaced.ts"), spaced);

    seen(&context, "a.ts", "one one\n");
    let mut args = json!({ "path": "a.ts", "oldString": "one", "newString": "two" });
    let refused = edit(&context, args.clone()).await.error.expect("an error");
    assert!(refused.contains("matches 2 places"), "{refused}");
    args["replaceAll"] = true.into();
    let data = edit(&context, args.clone()).await.data.expect("data");
    let shown = (&data["kind"], &data["add"], &data["del"]);
    assert_eq!(shown, (&json!("file"), &json!(1), &json!(1)));
    assert_eq!(text(&context, "a.ts"), "two two\n");

    std::fs::write(dir.join("a.ts"), "one\n").expect("a file");
    let changed = edit(&context, args).await.error.expect("an error");
    assert!(changed.contains("changed after it was read"), "{changed}");
    let unread = {
        std::fs::write(dir.join("b.ts"), "x\n").expect("a file");
        patch(&context, "*** Update File: b.ts\n@@\n-x\n+y").await
    };
    let error = unread.error.expect("an error");
    assert!(error.contains("Read b.ts before patching"), "{error}");
}
