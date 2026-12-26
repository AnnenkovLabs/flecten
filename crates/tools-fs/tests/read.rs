use fl_base::testing::temp_dir;
use fl_ports::ReadState;
use fl_tools_fs::read_tool;
use serde_json::json;

use crate::support::{context, put, run};

#[tokio::test]
async fn slices_pages_and_remembers() {
    let dir = temp_dir();
    let text: String = (1..=30).map(|n| format!("line {n}\n")).collect();
    put(&dir, "a.txt", &text);
    put(&dir, "bom.txt", "\u{feff}hello\r\nworld\r\n");
    let context = context(&dir);
    let read = read_tool(false);
    let part = run(
        &read,
        json!({"path": "a.txt", "offset": 2, "limit": 2}),
        &context,
    )
    .await;
    assert_eq!(
        part.output,
        "2: line 2\n3: line 3\n\n[27 more lines. Use offset=4 to continue.]"
    );
    let again = run(
        &read,
        json!({"path": "a.txt", "offset": 2, "limit": 2}),
        &context,
    )
    .await;
    assert!(again.output.contains("unchanged since earlier read"));
    let tail = run(&read, json!({"path": "a.txt", "offset": -2}), &context).await;
    assert_eq!(tail.output, "29: line 29\n30: line 30");
    let beyond = run(&read, json!({"path": "a.txt", "offset": 99}), &context).await;
    assert_eq!(
        beyond.error.as_deref(),
        Some("Offset 99 is beyond the end of the file (30 lines)")
    );
    let bom = run(&read, json!({"path": "bom.txt"}), &context).await;
    assert_eq!(bom.output, "1: hello\n2: world");
    let path = dir.join("bom.txt");
    let state = context
        .reads
        .verify(&path.to_string_lossy(), "\u{feff}hello\r\nworld\r\n");
    assert_eq!(state, ReadState::Current);
    let missing = run(&read, json!({"path": "../gone.txt"}), &context).await;
    assert_eq!(
        missing.error.as_deref(),
        Some("File not found: ../gone.txt.")
    );
    let near = run(&read, json!({"path": "a.tx"}), &context).await;
    assert_eq!(
        near.error.as_deref(),
        Some("File not found: a.tx. Did you mean: a.txt?")
    );
    let folder = run(&read, json!({"path": "."}), &context).await;
    assert_eq!(
        folder.output,
        "Directory . (2 entries):\n1: a.txt\n2: bom.txt"
    );
}

#[tokio::test]
async fn a_long_line_has_a_cursor() {
    let dir = temp_dir();
    put(&dir, "long.txt", &format!("{}\nshort\n", "é".repeat(3000)));
    let context = context(&dir);
    let read = read_tool(false);
    let cut = run(&read, json!({"path": "long.txt"}), &context).await;
    assert!(
        cut.output.contains("characterOffset=2000 to inspect]"),
        "{}",
        cut.output
    );
    let rest = run(
        &read,
        json!({"path": "long.txt", "offset": 1, "characterOffset": 2999}),
        &context,
    )
    .await;
    assert_eq!(
        rest.output,
        "1: é\n\n[Line complete. Use offset=2 for the next line.]"
    );
}

#[tokio::test]
async fn a_line_past_the_byte_limit_has_its_length_and_no_hash() {
    let dir = temp_dir();
    put(&dir, "big.txt", &format!("{}\nshort\n", "a".repeat(3000)));
    let mut context = context(&dir);
    context.limits.max_output_bytes = 2500;
    let read = run(
        &read_tool(true),
        json!({"path": "big.txt", "limit": 2}),
        &context,
    )
    .await;
    assert!(read.output.starts_with("1: "), "{}", read.output);
    assert!(read.output.contains("3000 chars"), "{}", read.output);
}

#[tokio::test]
async fn a_large_file_is_streamed_from_either_end() {
    let dir = temp_dir();
    let text: String = (1..=300_000).map(|n| format!("{n:0>80}\n")).collect();
    put(&dir, "big.log", &text);
    let context = context(&dir);
    let read = read_tool(false);
    let head = run(&read, json!({"path": "big.log", "limit": 1}), &context).await;
    assert!(
        head.output
            .starts_with(&format!("1: {:0>80}\n\n[File continues after line 1.", 1))
    );
    let tail = run(&read, json!({"path": "big.log", "offset": -1}), &context).await;
    assert_eq!(tail.output, format!("300000: {:0>80}", 300_000));
}

#[tokio::test]
async fn notebooks_read_as_cells() {
    let dir = temp_dir();
    put(
        &dir,
        "n.ipynb",
        r#"{"nbformat":4,"cells":[{"cell_type":"code","id":"c1","execution_count":2,"source":["a\n","b"],"outputs":[{"output_type":"stream","text":["hi\n"]}]}]}"#,
    );
    let result = run(
        &read_tool(false),
        json!({"path": "n.ipynb"}),
        &context(&dir),
    )
    .await;
    assert_eq!(
        result.output,
        "1: --- Cell 1 (code [2], id: c1) ---\n2: a\n3: b\n4: [Output]\n5: hi"
    );
}

#[tokio::test]
async fn a_read_brings_the_instructions_of_its_folder_once_and_hides_no_line() {
    let dir = temp_dir();
    put(&dir, "sub/AGENTS.md", "SUB_LOCAL_RULE");
    let rule = "---\npaths:\n  - sub/**/*.ts\n---\nSTRICT_TS_RULE\n";
    put(&dir, ".flecten/rules/ts.md", rule);
    let wide = format!("const a = \"{}\";\nconst b = 2;\n", "x".repeat(3000));
    put(&dir, "sub/wide.ts", &wide);
    let context = context(&dir);
    let read = read_tool(false);
    let file = run(&read, json!({"path": "sub/wide.ts"}), &context).await;
    assert!(file.output.contains("line truncated"), "{}", file.output);
    assert!(file.output.contains("2: const b = 2;"), "{}", file.output);
    let notice = file.notice.expect("instructions");
    for rule in ["SUB_LOCAL_RULE", "STRICT_TS_RULE"] {
        assert!(notice.contains(rule), "{notice}");
    }
}

#[tokio::test]
async fn text_that_left_the_context_or_changed_is_shown_again() {
    let dir = temp_dir();
    put(&dir, "a.ts", "const a = 1;\n");
    let context = context(&dir);
    let read = read_tool(false);
    let args = json!({"path": "a.ts"});
    let shown = |text: &str| format!("1: {text}");
    let first = run(&read, args.clone(), &context).await;
    assert_eq!(first.output, shown("const a = 1;"));
    let second = run(&read, args.clone(), &context).await;
    assert!(second.output.contains("unchanged since earlier read"));
    context.reads.clear_shown();
    let compacted = run(&read, args.clone(), &context).await;
    assert_eq!(compacted.output, shown("const a = 1;"));
    put(&dir, "a.ts", "const a = 2;\n");
    let changed = run(&read, args, &context).await;
    assert_eq!(changed.output, shown("const a = 2;"));
}

#[tokio::test]
async fn a_read_ends_with_the_function_and_names_the_rest() {
    let dir = temp_dir();
    let code = "export function firstHelper(a: number): number {\n  const doubled = a * 2;\n  const tripled = a * 3;\n  return doubled + tripled;\n}\n\nexport function secondTarget(input: string): string {\n  const clean = input.trim();\n  return clean.toUpperCase();\n}\n";
    put(&dir, "mod.ts", code);
    let read = read_tool(false);
    let part = run(
        &read,
        json!({"path": "mod.ts", "offset": 1, "limit": 3}),
        &context(&dir),
    )
    .await;
    assert!(part.output.contains("\n5: }\n"), "{}", part.output);
    assert!(
        part.output
            .contains("Remaining symbols in file: secondTarget (L7-10)"),
        "{}",
        part.output
    );
}

#[tokio::test]
async fn only_a_file_with_text_is_read() {
    let dir = temp_dir();
    let read = read_tool(false);
    std::fs::write(dir.join("bin.dat"), [0x61, 0, 0x62, 0]).expect("a file");
    let binary = run(&read, json!({"path": "bin.dat"}), &context(&dir)).await;
    assert!(binary.error.expect("an error").contains("binary"));
    if cfg!(unix) {
        let made = std::process::Command::new("mkfifo")
            .arg(dir.join("pipe"))
            .status();
        assert!(made.is_ok_and(|status| status.success()));
        let pipe = run(&read, json!({"path": "pipe"}), &context(&dir)).await;
        assert!(pipe.error.expect("an error").contains("not a regular file"));
    }
}

#[test]
fn only_a_model_without_eyes_is_offered_a_question_about_an_image() {
    for offered in [true, false] {
        let tool = read_tool(offered);
        assert_eq!(
            tool.spec().parameters["properties"].get("focus").is_some(),
            offered
        );
    }
}

#[tokio::test]
async fn hashes_stand_before_the_lines_of_every_file_but_python() {
    let dir = temp_dir();
    put(&dir, "app.ts", "export const x = 1;\n");
    put(&dir, "app.py", "def f():\n    return 1\n");
    let mut context = context(&dir);
    context.hashline = true;
    let read = read_tool(false);
    let script = run(&read, json!({"path": "app.ts"}), &context).await.output;
    assert!(script.contains("|export const x = 1;"), "{script}");
    let python = run(&read, json!({"path": "app.py"}), &context).await.output;
    assert!(python.contains("1: def f():"), "{python}");
}
