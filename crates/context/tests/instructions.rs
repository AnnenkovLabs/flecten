use std::fs;
use std::path::Path;

use fl_base::testing::temp_dir;
use fl_context::*;

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn own(root: &Path, nested: bool) -> InstructionLocations {
    InstructionLocations {
        managed: Some(vec![root.join("managed.md")]),
        user: Some(vec![root.join("user.md")]),
        project: Some(vec![root.join("AGENTS.md")]),
        local: Some(vec![root.join("local.md")]),
        nested: Some(nested),
        ..InstructionLocations::default()
    }
}

#[tokio::test]
async fn loads_in_order_with_imports_and_conflicts() {
    let root = temp_dir();
    write(&root, "managed.md", "# Style\nshort\n");
    write(&root, "user.md", "u");
    write(
        &root,
        "AGENTS.md",
        "# Style\nlong\n```\n# not a heading\n```\n@docs/a.md\n@AGENTS.md/x\n@../out.md",
    );
    write(&root, "docs/a.md", "imported");
    write(&root, "local.md", "  ");
    write(&root, "sub/CLAUDE.md", "nested text");
    write(&root, "node_modules/AGENTS.md", "ignored");
    let bundle = load_instructions(&root, own(&root, true)).await.unwrap();
    let kinds: Vec<_> = bundle.sources.iter().map(|s| s.kind.as_str()).collect();
    assert_eq!(kinds, ["managed", "user", "project", "nested"]);
    assert!(
        bundle.sources[2]
            .text
            .ends_with("<!-- imported from docs/a.md -->\nimported")
    );
    assert!(bundle.text.contains("Applies to files under: "));
    assert_eq!(bundle.conflicts.len(), 1);
    assert_eq!(bundle.conflicts[0].heading, "Style");
}

#[tokio::test]
async fn cuts_an_oversized_file_at_the_budget() {
    let root = temp_dir();
    write(&root, "AGENTS.md", &format!("a{}", "й".repeat(40_000)));
    let bundle = load_instructions(&root, own(&root, false)).await.unwrap();
    let text = &bundle.sources[0].text;
    assert!(text.contains("[Instruction file truncated at startup budget"));
    assert!(!text.contains('\u{fffd}'));
    assert!(bundle.text.contains("Deferred project instructions"));
}

#[tokio::test]
async fn nested_files_share_one_budget() {
    let root = temp_dir();
    write(
        &root,
        "AGENTS.md",
        &format!("ROOT_RULE\n{}", "x".repeat(32_000)),
    );
    for index in 0..4 {
        let text = format!("NESTED_{index}\n{}", "x".repeat(20_000));
        write(&root, &format!("project-{index}/AGENTS.md"), &text);
    }
    let bundle = load_instructions(&root, own(&root, true)).await.unwrap();
    let kinds: Vec<_> = bundle.sources.iter().map(|s| s.kind.as_str()).collect();
    assert_eq!(kinds, ["project", "nested"]);
    assert!(bundle.text.len() < 66_000 && bundle.text.contains("ROOT_RULE"));
    assert!(
        bundle
            .text
            .contains("Nested instruction preload reached its limit")
    );
}

#[tokio::test]
async fn parents_load_only_inside_a_repository() {
    let root = temp_dir();
    write(&root, "AGENTS.md", "outer");
    write(&root, "app/AGENTS.md", "inner");
    let cwd = root.join("app");
    let project = |locations: InstructionLocations| locations.project.unwrap();
    // The test folder lies in the target folder of a repository, so give it its own root.
    write(&root, ".git/HEAD", "");
    let found = project(default_instruction_locations(&cwd));
    assert_eq!(found[0], root.join("AGENTS.md"));
    assert_eq!(found.last(), Some(&cwd.join("CLAUDE.md")));
}

#[test]
fn rule_frontmatter_lists_paths() {
    let rule = parse_rule_frontmatter("---\r\npaths:\n  - \"src/**\"\n  - '*.rs'\n---\nBody\n");
    assert_eq!(rule.paths, ["src/**", "*.rs"]);
    assert_eq!(rule.body, "Body");
    let inline = parse_rule_frontmatter("---\npaths: [a, \"b\"]\n---\n");
    assert_eq!(inline.paths, ["a", "b"]);
    assert!(parse_rule_frontmatter("---\nopen").paths.is_empty());
}
