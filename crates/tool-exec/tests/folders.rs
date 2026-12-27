//! Folders outside the project.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use fl_events::approval::{
    ApprovalChoice, PermissionAction as Action, PermissionPolicy as Policy, PermissionRule,
};
use fl_ports::testing::FakeTool;
use fl_ports::{ExecutionBoundary, OsSandbox};
use serde_json::json;

use crate::support::{Chat, User, error, mutating, ok, options, recording, rule, text, tool};

fn rules() -> Vec<PermissionRule> {
    vec![
        rule(Action::ExternalPath, Policy::Ask),
        rule(Action::Read, Policy::Allow),
        rule(Action::Write, Policy::Allow),
        rule(Action::Shell, Policy::Allow),
    ]
}

/// A chat with `read` and `write` and a folder `outside` next to its project.
fn chat() -> (Chat, PathBuf) {
    let write = mutating(FakeTool::new("write", "written"));
    let mut chat = Chat::new(vec![FakeTool::new("read", "content"), write]);
    chat.sandbox();
    let outside = chat.dir.join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("a.txt"), "a").unwrap();
    std::fs::write(outside.join("b.txt"), "b").unwrap();
    (chat, outside)
}

fn in_folder(folder: &Path, file: &str) -> serde_json::Value {
    json!({ "path": text(&folder.join(file)) })
}

#[tokio::test]
async fn a_grant_for_the_chat_covers_the_whole_folder() {
    let (mut chat, outside) = chat();
    let engine = chat.rules(rules());
    let user = chat.user(&engine, |_| ApprovalChoice::AllowSession);
    assert!(chat.one("read", in_folder(&outside, "a.txt")).await.ok);
    assert!(chat.one("read", in_folder(&outside, "b.txt")).await.ok);
    assert!(chat.one("write", in_folder(&outside, "new.txt")).await.ok);
    assert_eq!(user.questions(), 1);
    let asked = &user.asked.lock().unwrap()[0];
    assert_eq!(asked.request.action, Action::ExternalPath);
    assert_eq!(asked.request.path.as_deref(), Some(text(&outside).as_str()));
}

#[tokio::test]
async fn an_answer_for_once_opens_one_call() {
    let (mut chat, outside) = chat();
    let engine = chat.rules(rules());
    let user = chat.user(&engine, |_| ApprovalChoice::AllowOnce);
    assert!(chat.one("read", in_folder(&outside, "a.txt")).await.ok);
    assert!(chat.one("read", in_folder(&outside, "a.txt")).await.ok);
    assert_eq!(user.questions(), 2);
}

#[tokio::test]
async fn calls_side_by_side_share_one_question() {
    let (mut chat, outside) = chat();
    chat.execution.parallel_tools = true;
    let engine = chat.rules(rules());
    let user = chat.user(&engine, |_| ApprovalChoice::AllowSession);
    let results = chat
        .run(&[
            ("read", in_folder(&outside, "a.txt")),
            ("read", in_folder(&outside, "b.txt")),
        ])
        .await;
    assert!(results.iter().all(|call| call.result.ok));
    assert_eq!(user.questions(), 1);
}

#[tokio::test]
async fn words_written_while_opening_a_folder_reach_the_model() {
    let (mut chat, outside) = chat();
    let engine = chat.rules(rules());
    chat.ask(User::saying(
        &engine,
        ApprovalChoice::AllowOnce,
        "Only this file",
    ));
    let result = chat.one("read", in_folder(&outside, "a.txt")).await;
    assert_eq!(
        result.notice.as_deref(),
        Some("User feedback:\nOnly this file")
    );
}

#[tokio::test]
async fn a_protected_file_outside_is_refused_without_a_question() {
    let (mut chat, outside) = chat();
    std::fs::write(outside.join(".env"), "KEY=1").unwrap();
    let engine = chat.rules(rules());
    let user = chat.user(&engine, |_| ApprovalChoice::AllowSession);
    let result = chat.one("read", in_folder(&outside, ".env")).await;
    assert_eq!(result.data.unwrap()["kind"], "sandbox");

    let denied = PermissionRule {
        path_prefix: Some(text(&outside.join("a.txt"))),
        ..rule(Action::ExternalPath, Policy::Deny)
    };
    engine.replace_rules(options([rules(), vec![denied]].concat()));
    let result = chat.one("read", in_folder(&outside, "a.txt")).await;
    assert!(!result.ok, "{result:?}");
    assert_eq!(user.questions(), 0);
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_moved_during_the_question_does_not_borrow_the_grant() {
    let (read, ran) = recording("read");
    let mut chat = Chat::new(vec![read]);
    let (first, second) = (chat.dir.join("first"), chat.dir.join("second"));
    for folder in [&first, &second] {
        std::fs::create_dir(folder).unwrap();
        std::fs::write(folder.join("a.txt"), "a").unwrap();
    }
    let link = chat.dir.join("link");
    std::os::unix::fs::symlink(&first, &link).unwrap();
    let engine = chat.rules(rules());
    let (moved, target) = (link.clone(), second.clone());
    chat.user(&engine, move |_| {
        std::fs::remove_file(&moved).unwrap();
        std::os::unix::fs::symlink(&target, &moved).unwrap();
        ApprovalChoice::AllowOnce
    });
    let result = chat.one("read", in_folder(&link, "a.txt")).await;
    assert_eq!(
        error(&result),
        "Directory access changed before execution. Request access again."
    );
    assert!(ran.lock().unwrap().is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn a_folder_replaced_by_a_link_needs_its_own_grant() {
    let (mut chat, outside) = chat();
    let engine = chat.rules(rules());
    let user = chat.user(&engine, |_| ApprovalChoice::AllowSession);
    assert!(chat.one("read", in_folder(&outside, "a.txt")).await.ok);
    let moved = chat.dir.join("moved");
    std::fs::rename(&outside, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &outside).unwrap();
    assert!(chat.one("read", in_folder(&outside, "a.txt")).await.ok);
    let asked = user.asked.lock().unwrap();
    let folders: Vec<_> = asked
        .iter()
        .map(|prompt| prompt.request.path.clone())
        .collect();
    assert_eq!(folders, [Some(text(&outside)), Some(text(&moved))]);
}

#[tokio::test]
async fn a_folder_opened_for_a_command_is_writable_in_its_process() {
    let seen = Arc::<Mutex<Option<Arc<OsSandbox>>>>::default();
    let log = seen.clone();
    let bash = tool("bash", move |_, context| {
        *log.lock().unwrap() = context.current_boundary().os_sandbox;
        async { ok("done") }
    });
    let mut chat = Chat::new(vec![mutating(bash)]);
    let outside = chat.dir.join("outside");
    std::fs::create_dir(&outside).unwrap();
    let boundary = ExecutionBoundary {
        os_sandbox: Some(Arc::new(sandbox(&chat.root))),
        ..chat.execution.context.boundary.clone()
    };
    chat.execution.context.security = Some(Arc::new(move || boundary.clone()));
    let engine = chat.rules(rules());
    let user = chat.user(&engine, |_| ApprovalChoice::AllowOnce);
    let command = format!("cat {}/a.txt", text(&outside));
    let args = json!({ "command": command, "cwd": text(&outside) });
    assert!(chat.one("bash", args).await.ok);
    assert_eq!(user.questions(), 1);
    let sandbox = seen.lock().unwrap().take().unwrap();
    assert!(sandbox.writable_paths.contains(&outside));
}

fn sandbox(root: &Path) -> OsSandbox {
    OsSandbox {
        enabled: true,
        allow_network: true,
        workspace_root: root.to_owned(),
        env_allowlist: Vec::new(),
        writable_paths: Vec::new(),
        read_only_paths: Vec::new(),
        read_denied_paths: Vec::new(),
        closed_paths: Vec::new(),
        temporary_directory: None,
        isolated: false,
    }
}

#[tokio::test]
async fn a_grant_ends_with_the_rules_it_was_given_under() {
    let (mut chat, outside) = chat();
    let engine = chat.rules(rules());
    let user = chat.user(&engine, |_| ApprovalChoice::AllowSession);
    assert!(chat.one("read", in_folder(&outside, "a.txt")).await.ok);
    let mut stricter = rules();
    stricter[0].policy = Policy::Deny;
    engine.replace_rules(options(stricter));
    assert!(!chat.one("read", in_folder(&outside, "a.txt")).await.ok);
    assert_eq!(user.questions(), 1);
}

/// `~` names the home folder for the tools, so it has to name it for the rules.
#[tokio::test]
async fn a_path_below_the_home_folder_is_outside_the_project() {
    let (mut chat, _) = chat();
    let engine = chat.rules(rules());
    let user = chat.user(&engine, |_| ApprovalChoice::Deny);
    let result = chat
        .one("read", json!({ "path": "~/no-such-folder/a.txt" }))
        .await;
    assert!(!result.ok);
    let asked = user.asked.lock().unwrap();
    assert_eq!(asked[0].request.action, Action::ExternalPath);
    let home = fl_base::paths::home_dir();
    assert!(
        asked[0]
            .request
            .paths
            .iter()
            .any(|path| Path::new(path).starts_with(&home))
    );
}
