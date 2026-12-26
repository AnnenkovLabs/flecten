use std::path::Path;
use std::sync::{Arc, Mutex};

use fl_base::BoxFuture;
use fl_base::testing::temp_dir;
use fl_ports::{CodeSymbols, ExternalFileChange, FileSymbol, ReadState, ReadTracker, ShownRange};
use fl_prompt::*;

#[derive(Default)]
struct Reads(Mutex<Vec<String>>);

impl ReadTracker for Reads {
    fn record(&self, path: &str, _: &str) {
        self.0.lock().unwrap().push(path.to_owned());
    }
    fn forget(&self, _: &str) {}
    fn clear(&self) {}
    fn clear_shown(&self) {}
    fn mark_instruction_seen(&self, _: &str) -> bool {
        true
    }
    fn recent_paths(&self, _: usize) -> Vec<String> {
        Vec::new()
    }
    fn detect_external_changes(&self, _: usize) -> BoxFuture<'_, Vec<ExternalFileChange>> {
        Box::pin(async { Vec::new() })
    }
    fn was_read(&self, _: &str) -> bool {
        false
    }
    fn verify(&self, _: &str, _: &str) -> ReadState {
        ReadState::Unread
    }
    fn mark_symbol_shown(&self, _: ShownRange<'_>, _: &str) -> bool {
        false
    }
    fn was_range_shown(&self, _: ShownRange<'_>, _: &str) -> bool {
        false
    }
    fn mark_range_shown(&self, _: ShownRange<'_>, _: &str) {}
}

struct Names;

impl CodeSymbols for Names {
    fn file_symbols(&self, _: &Path, text: &str) -> Vec<FileSymbol> {
        let symbol = |name: &str| FileSymbol {
            name: name.into(),
            method: false,
            exported: true,
        };
        text.split_whitespace().map(symbol).collect()
    }
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[tokio::test]
async fn preflight_shows_named_files_and_records_only_whole_ones() {
    let dir = temp_dir();
    let cwd: &Path = &dir;
    write(
        cwd,
        "package.json",
        r#"{"scripts":{"test":"vitest run"},"packageManager":"bun@1"}"#,
    );
    write(cwd, "src/short.ts", "a\nb");
    write(cwd, ".github/long.yml", &"x\n".repeat(200));
    write(cwd, "src/secret.ts", "key");
    let reads = Arc::new(Reads::default());
    let options = PreflightOptions {
        budget: std::time::Duration::from_secs(5),
        ..PreflightOptions::new(Arc::new(|path| !path.ends_with("secret.ts")))
    };
    let prompt = "Look at ./src/short.ts, .github/long.yml and src/secret.ts.";
    let bundle = build_zero_step_preflight(cwd, prompt, reads.clone(), options)
        .await
        .unwrap();
    assert_eq!(bundle.preloaded_files, ["src/short.ts", ".github/long.yml"]);
    assert_eq!(
        bundle.detected_check_command.as_deref(),
        Some("bun run test")
    );
    assert!(
        bundle
            .text
            .contains("### Preloaded: src/short.ts\n1: a\n2: b")
    );
    assert!(bundle.text.contains("[111 more lines]"));
    assert_eq!(reads.0.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn repository_map_ranks_sources_and_keeps_its_text() {
    let dir = temp_dir();
    let cwd: &Path = &dir;
    write(cwd, "src/main.ts", "start stop start");
    write(cwd, "tests/main.test.ts", "t");
    write(cwd, "node_modules/x/index.js", "x");
    write(cwd, "package.json", r#"{"scripts":{"z":"1","test":"2"}}"#);
    let names: Arc<dyn CodeSymbols> = Arc::new(Names);
    let first = startup_repo_map(cwd, Some(names.clone()), 0).await.unwrap();
    assert!(first.contains("Package scripts: test, z"));
    assert!(
        first.ends_with("\n- src/main.ts: start, stop\n- tests/main.test.ts: t"),
        "{first}"
    );
    write(cwd, "src/new.ts", "n");
    assert_eq!(startup_repo_map(cwd, Some(names), 1).await.unwrap(), first);
}

#[test]
fn git_block_omits_a_status_that_could_not_be_read() {
    let mut snapshot = GitSnapshot {
        branch: "work".into(),
        default_branch: Some("main".into()),
        status_lines: Some(vec![" M a".into()]),
        total_dirty: 3,
        recent_commits: vec!["abc one".into()],
    };
    assert_eq!(
        format_git_snapshot(&snapshot),
        "Git branch: work (default: main)\nGit status (3 changed (+2 more)):\n   M a\nRecent commits:\n  abc one"
    );
    snapshot.status_lines = None;
    assert!(!format_git_snapshot(&snapshot).contains("status"));
}

#[tokio::test]
async fn slash_commands_expand_once_and_project_wins() {
    let dir = temp_dir();
    let (home, cwd) = (dir.join("home"), dir.join("work"));
    write(&home, ".claude/commands/Fix.md", "user");
    write(
        &cwd,
        ".flecten/commands/fix.md",
        "---\ndescription: Old\ndescription: Mend\nargument-hint: what\n---\nDo $ARGUMENTS, first $1",
    );
    let commands = load_custom_commands(command_directories(&cwd, &home)).await;
    assert_eq!(commands.len(), 1);
    assert_eq!(
        (commands[0].description.as_str(), commands[0].scope),
        ("Mend", CommandScope::Project)
    );
    let expand = |prompt: &str| expand_slash_prompt(prompt, &commands, &["pdf".to_owned()]);
    assert_eq!(expand("/fix cost $5 $$"), "Do cost $5 $$, first cost");
    assert_eq!(expand("/fixes now"), "/fixes now");
    assert!(expand("/pdf").contains("(no extra arguments)"));
    assert!(expand("/continue please").ends_with("\n\nplease"));
    assert_eq!(expand("/FIX $1 now"), "Do $1 now, first $1");
}

#[tokio::test]
async fn commands_keep_letters_of_any_language_and_dots() {
    let (home, cwd) = (temp_dir(), temp_dir());
    for name in ["Review.md", "тест.md", "cmd.v2.md", "two words.md"] {
        write(&cwd, &format!(".flecten/commands/{name}"), "Body");
    }
    let commands = load_custom_commands(command_directories(&cwd, &home)).await;
    let mut names: Vec<_> = commands
        .iter()
        .map(|command| command.name.as_str())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["cmd.v2", "review", "two-words", "тест"]);
    for prompt in ["/Review", "/ТЕСТ", "/cmd.v2", "/two-words"] {
        assert_eq!(expand_slash_prompt(prompt, &commands, &[]), "Body");
    }
}
