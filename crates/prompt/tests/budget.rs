//! What the model is told in which role, and what fits.

use std::path::Path;

use fl_base::testing::temp_dir;
use fl_context::InstructionLocations;
use fl_events::event::RunRole;
use fl_prompt::*;

fn only(project: Vec<std::path::PathBuf>) -> InstructionLocations {
    InstructionLocations {
        managed: Some(Vec::new()),
        user: Some(Vec::new()),
        project: Some(project),
        local: Some(Vec::new()),
        ..InstructionLocations::default()
    }
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[tokio::test]
async fn each_role_learns_how_to_answer_and_none_reads_foreign_projects() {
    let dir = temp_dir();
    let cwd: &Path = &dir;
    let rules: String = (0..600)
        .map(|index| format!("- rule {index}: keep it\n"))
        .collect();
    write(cwd, "AGENTS.md", &format!("ROOT_RULE\n{rules}LAST_RULE"));
    for index in 0..8 {
        let text = format!("UNRELATED_{index}\n{}", "x".repeat(20_000));
        write(cwd, &format!("project-{index}/AGENTS.md"), &text);
    }
    let structured = Some(ResponseFormat::Structured);
    for (role, response_format, html) in [
        (None, None, true),
        (Some(RunRole::Talker), None, true),
        (Some(RunRole::Worker), None, false),
        (None, structured, false),
    ] {
        let options = BuildPromptOptions {
            role,
            response_format,
            instructions: only(vec![cwd.join("AGENTS.md")]),
            ..BuildPromptOptions::default()
        };
        let built = build_prompt(cwd, options).await.unwrap();
        let system = &built.system;
        assert_eq!(system.contains("## HTML output"), html, "{role:?}");
        assert_eq!(built.instructions.sources.len(), 1);
        for part in [
            "ROOT_RULE",
            "LAST_RULE",
            "Read nested instructions only for the files",
        ] {
            assert!(system.contains(part), "{role:?}: {part}");
        }
        assert!(!system.contains("UNRELATED_"));
        assert!(!built.budget.over_budget && built.budget.trimmed.is_empty());
        let worker = role == Some(RunRole::Worker);
        assert_eq!(system.contains("ordinary English Markdown"), worker);
    }
}

#[tokio::test]
async fn a_long_section_fills_the_room_and_the_stamp_says_that_it_was_cut() {
    let dir = temp_dir();
    let build = |text: String, cap: u64| {
        let skills = PromptSection {
            id: Some("skills".into()),
            text,
            ..PromptSection::default()
        };
        let options = BuildPromptOptions {
            sections: vec![skills],
            max_prompt_tokens: Some(cap),
            instructions: only(Vec::new()),
            ..BuildPromptOptions::default()
        };
        build_prompt(&dir, options)
    };
    for text in [
        "S".repeat(100_000),
        "S\n".repeat(30_000),
        "const x = [1];\n".repeat(8_000),
    ] {
        let stamp = prompt_stamp(&build(text, 4_000).await.unwrap(), 4_000);
        let skills = stamp.parts.iter().find(|part| part.id == "skills").unwrap();
        assert!(skills.trimmed && !stamp.over_budget);
        assert!((3_001..=4_000).contains(&stamp.tokens), "{}", stamp.tokens);
    }
    let tight = build(String::new(), 500).await.unwrap();
    assert!(prompt_stamp(&tight, 500).over_budget);
}

#[test]
fn a_version_ignores_exactly_what_counts_as_white_space() {
    let spaces: String = [
        '\t', '\n', '\u{b}', '\u{c}', '\r', ' ', '\u{a0}', '\u{2003}', '\u{2028}', '\u{3000}',
        '\u{feff}',
    ]
    .iter()
    .collect();
    let spaced = format!("{spaces}alpha{spaces}beta gamma{spaces}");
    assert_eq!(prompt_version(&spaced), prompt_version("alpha beta gamma"));
    assert_ne!(
        prompt_version("alpha\u{85}beta"),
        prompt_version("alpha beta")
    );
}

#[tokio::test]
async fn a_map_is_rebuilt_behind_the_chat_when_it_is_old() {
    let dir = temp_dir();
    write(&dir, "src/main.ts", "main");
    let now = fl_base::time::now_ms();
    let map = |at| startup_repo_map(&dir, None, at);
    let first = map(now).await.unwrap();
    write(&dir, "src/added.ts", "added");
    assert_eq!(map(now + 1_000).await.unwrap(), first);
    assert_eq!(map(now + 11 * 60_000).await.unwrap(), first);
    for _ in 0..200 {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        if map(now + 2_000).await.unwrap().contains("src/added.ts") {
            return;
        }
    }
    panic!("the map stayed as it was");
}

#[tokio::test]
async fn a_frozen_prompt_does_not_ask_git_again() {
    let dir = temp_dir();
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(args)
            .current_dir(&*dir)
            .output()
            .unwrap();
        assert!(done.status.success(), "{args:?}: {done:?}");
    };
    git(&["init", "-q"]);
    write(&dir, "a.txt", "a\n");
    git(&["add", "a.txt"]);
    git(&["commit", "-q", "-m", "init"]);
    let first = collect_git_snapshot(&dir, false).await;
    assert_eq!(first.as_ref().unwrap().total_dirty, 0);
    write(&dir, "b.txt", "b\n");
    assert_eq!(collect_git_snapshot(&dir, true).await, first);
    assert_eq!(
        collect_git_snapshot(&dir, false).await.unwrap().total_dirty,
        1
    );
}
