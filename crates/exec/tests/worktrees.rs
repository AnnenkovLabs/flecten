use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use fl_base::Error;
use fl_base::testing::{TempDir, temp_dir};
use fl_exec::sandbox::{
    NewSandbox, PORT_BLOCK, SandboxCreated, SandboxFinish, SandboxManager, SandboxManagerOptions,
    SandboxOwner, SandboxOwnerKind, SandboxState, codes, exclude_state,
};

pub struct Fixture {
    pub repo: PathBuf,
    pub state: PathBuf,
    pub manager: SandboxManager,
    _folder: TempDir,
}

pub fn git(cwd: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@localhost"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .current_dir(cwd)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "git {args:?}: {said}");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

pub fn write(folder: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

pub fn read(folder: impl AsRef<Path>, name: &str) -> String {
    fs::read_to_string(folder.as_ref().join(name)).unwrap()
}

/// A repository with one commit of the files.
pub fn fixture(files: &[(&str, &str)], trusted: bool) -> Fixture {
    let folder = temp_dir();
    let (repo, state) = (folder.join("repo"), folder.join("state"));
    fs::create_dir_all(&repo).unwrap();
    write(&repo, files);
    git(&repo, &["init", "--quiet"]);
    git(&repo, &["add", "--all"]);
    git(&repo, &["commit", "--quiet", "-m", "first"]);
    let manager = SandboxManager::new(SandboxManagerOptions {
        project: repo.clone(),
        root: Some(state.join("worktrees")),
        ports: Some(state.join("ports")),
        trusted: Some(Arc::new(move || trusted)),
    });
    Fixture {
        repo,
        state,
        manager,
        _folder: folder,
    }
}

pub fn simple() -> Fixture {
    fixture(&[("README.md", "hello\n")], false)
}

pub fn owner(session: Option<&str>) -> SandboxOwner {
    SandboxOwner {
        kind: SandboxOwnerKind::Subagent,
        label: "implement".to_owned(),
        session_id: session.map(str::to_owned),
    }
}

impl Fixture {
    pub async fn sandbox(&self) -> SandboxCreated {
        self.manager
            .create(NewSandbox::new(owner(None)))
            .await
            .unwrap()
    }

    pub fn branches(&self) -> String {
        git(&self.repo, &["branch", "--list", "flecten/*"])
    }
}

pub fn code<T>(result: Result<T, Error>) -> &'static str {
    match result {
        Ok(_) => "no error",
        Err(error) => error.code.as_str(),
    }
}

#[tokio::test]
async fn a_sandbox_is_cut_from_the_commit_of_the_checkout() {
    let made = fixture(&[("src/app.ts", "a = 1\n")], false);
    write(&made.repo, &[("src/app.ts", "a = 2\n")]);
    let created = made.sandbox().await;
    let record = &created.record;
    assert_eq!(record.branch, format!("flecten/{}", record.id));
    assert_eq!(record.base, git(&made.repo, &["rev-parse", "HEAD"]));
    let folder = Path::new(&record.path);
    assert_eq!(
        git(folder, &["rev-parse", "--abbrev-ref", "HEAD"]),
        record.branch
    );
    assert_eq!(read(folder, "src/app.ts"), "a = 1\n");
    assert_eq!(record.port % PORT_BLOCK, 0);
    assert!((4000..32_000).contains(&record.port));
    // The state folder of the app never shows in the status of the checkout.
    assert_eq!(git(&made.repo, &["status", "--porcelain"]), "M src/app.ts");

    let listed = serde_json::to_value(made.manager.list().await).unwrap();
    let expected = serde_json::json!([{
        "id": record.id, "path": record.path, "branch": record.branch, "base": record.base,
        "repo": record.repo, "commonDir": record.common_dir, "port": record.port,
        "createdAt": record.created_at, "owner": { "kind": "subagent", "label": "implement" },
        "state": "active",
        "status": {
            "dirty": 0, "commits": 0, "files": 0, "insertions": 0, "deletions": 0, "ignored": 0,
        },
    }]);
    assert_eq!(listed, expected);
}

#[tokio::test]
async fn sandboxes_made_at_once_do_not_collide() {
    let made = simple();
    let (one, two, three) = tokio::join!(made.sandbox(), made.sandbox(), made.sandbox());
    let mut ports = [one.record.port, two.record.port, three.record.port].to_vec();
    ports.sort_unstable();
    ports.dedup();
    assert_eq!(ports.len(), 3);
    let trees = git(&made.repo, &["worktree", "list", "--porcelain"]);
    let count = trees
        .lines()
        .filter(|line| line.starts_with("worktree "))
        .count();
    assert_eq!(count, 4);
}

#[tokio::test]
async fn a_sandbox_that_changed_nothing_goes_when_its_work_ends() {
    let made = simple();
    let record = made.sandbox().await.record;
    let done = made.manager.finish(&record.id, "unused").await.unwrap();
    assert_eq!(done, SandboxFinish::Removed);
    assert!(!Path::new(&record.path).exists());
    assert_eq!(made.branches(), "");
    assert!(made.manager.list().await.is_empty());
    assert_eq!(fs::read_dir(made.state.join("ports")).unwrap().count(), 0);
}

#[tokio::test]
async fn a_folder_deleted_by_hand_is_forgotten_and_its_branch_stays() {
    let made = simple();
    let record = made.sandbox().await.record;
    write(Path::new(&record.path), &[("kept.txt", "kept\n")]);
    made.manager.finish(&record.id, "kept work").await.unwrap();
    fs::remove_dir_all(&record.path).unwrap();
    assert!(made.manager.list().await[0].status.is_none());
    assert_eq!(made.manager.reconcile().await.unwrap(), 1);
    assert!(made.manager.list().await.is_empty());
    assert!(made.branches().contains(&record.branch));
    let unknown = codes::UNKNOWN_SANDBOX.as_str();
    assert_eq!(code(made.manager.apply(&record.id).await), unknown);
    assert_eq!(
        code(made.manager.remove("../outside", false).await),
        unknown
    );
}

#[tokio::test]
async fn a_failing_hook_does_not_cost_the_sandbox() {
    use std::os::unix::fs::PermissionsExt;
    let made = simple();
    let hook = made.repo.join(".git/hooks/post-checkout");
    write(
        &made.repo,
        &[(".git/hooks/post-checkout", "#!/bin/sh\nexit 1\n")],
    );
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        read(made.sandbox().await.record.path, "README.md"),
        "hello\n"
    );
}

#[tokio::test]
async fn a_sandbox_needs_a_repository_with_a_commit() {
    let made = simple();
    let plain = temp_dir();
    // Without its own repository the folder would be found inside the one of this project.
    let at = |project: &Path| {
        SandboxManager::new(SandboxManagerOptions {
            project: project.to_owned(),
            root: Some(made.state.join("other")),
            ports: Some(made.state.join("ports")),
            trusted: None,
        })
    };
    git(&plain, &["init", "--quiet"]);
    let result = at(&plain).create(NewSandbox::new(owner(None))).await;
    assert_eq!(code(result), codes::NO_COMMITS.as_str());
    write(&plain, &[("broken/.git", "gitdir: nowhere\n")]);
    let result = at(&plain.join("broken"))
        .create(NewSandbox::new(owner(None)))
        .await;
    assert_eq!(code(result), codes::NOT_A_REPOSITORY.as_str());
    assert!(!made.state.join("other").exists());
}

#[tokio::test]
async fn a_worktree_of_the_user_is_only_borrowed() {
    let made = simple();
    let tree = made.state.join("mine");
    let folder = tree.to_string_lossy().into_owned();
    git(
        &made.repo,
        &["worktree", "add", "--quiet", "-b", "mine", &folder],
    );
    let manager = &made.manager;
    let record = manager.adopt(owner(Some("one")), &folder).await.unwrap();
    assert!(record.external && record.branch == "mine");
    assert_eq!(manager.for_session("one").unwrap().id, record.id);
    let taken = manager.adopt(owner(Some("two")), &folder).await;
    assert_eq!(code(taken), codes::HAS_CHANGES.as_str());
    let missing = manager.adopt(owner(None), "nowhere").await;
    assert_eq!(code(missing), codes::UNKNOWN_SANDBOX.as_str());
    assert!(manager.adopt(owner(None), ".").await.is_err());

    manager.release("one").unwrap();
    assert!(manager.for_session("one").is_none());
    let again = manager.adopt(owner(Some("two")), &folder).await.unwrap();
    assert_eq!((again.id, again.port), (record.id.clone(), record.port));
    assert_eq!(again.state, SandboxState::Active);
    write(&tree, &[("draft.txt", "draft\n")]);
    assert_eq!(
        code(manager.apply(&record.id).await),
        codes::GIT_FAILED.as_str()
    );
    manager.remove(&record.id, false).await.unwrap();
    assert_eq!(read(&tree, "draft.txt"), "draft\n");
    assert!(git(&made.repo, &["branch"]).contains("mine"));
}

#[tokio::test]
async fn commits_on_a_branch_that_was_left_keep_the_worktree() {
    let made = simple();
    let created = made.manager.create(NewSandbox::new(owner(None))).await;
    let record = created.unwrap().record;
    let tree = Path::new(&record.path);
    write(tree, &[("work.txt", "work\n")]);
    git(tree, &["add", "--all"]);
    git(tree, &["commit", "--quiet", "-m", "work"]);
    git(tree, &["switch", "--quiet", "-c", "other", &record.base]);
    let refused = made.manager.remove(&record.id, false).await;
    assert_eq!(code(refused), codes::HAS_CHANGES.as_str());
    let log = git(&made.repo, &["log", "--format=%s", &record.branch]);
    assert!(log.starts_with("work"), "{log}");
}

#[test]
fn state_of_the_app_stays_out_of_commits_and_shared_parts_do_not() {
    let folder = temp_dir();
    git(&folder, &["init", "--quiet"]);
    let project = folder.join("apps/web");
    let files = [
        (".flecten/sessions/s/log.jsonl", ""),
        (".flecten/secrets.json", ""),
        (".flecten/skills/mine/SKILL.md", ""),
        (".flecten/sandbox.json", ""),
    ];
    write(&project, &files);
    exclude_state(&project).unwrap();
    exclude_state(&project).unwrap();
    let status = git(&folder, &["status", "--porcelain", "--untracked-files=all"]);
    let seen: Vec<&str> = status.lines().map(|line| line[3..].trim()).collect();
    assert_eq!(
        seen,
        [
            "apps/web/.flecten/sandbox.json",
            "apps/web/.flecten/skills/mine/SKILL.md"
        ]
    );
    let exclude = read(&folder, ".git/info/exclude");
    assert_eq!(exclude.matches("sandbox.json").count(), 1);
}
