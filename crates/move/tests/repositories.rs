//! Repositories in every state a person can leave them in, there and back.

use std::fs;
use std::path::Path;

use fl_exec::sandbox::{NewSandbox, SandboxOwner, SandboxOwnerKind};
use fl_move::refusal_code;
use fl_proto_services::moves::{MoveLanded, MovePlace};

use crate::support::*;

fn read(folder: impl AsRef<Path>, name: &str) -> String {
    fs::read_to_string(folder.as_ref().join(name)).unwrap()
}

fn branch(folder: &Path) -> String {
    git(folder, &["rev-parse", "--abbrev-ref", "HEAD"])
        .trim()
        .to_owned()
}

fn write(folder: impl AsRef<Path>, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = folder.as_ref().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

fn commit(folder: &Path, message: &str) {
    git(folder, &["add", "-A", "--sparse"]);
    git(folder, &["commit", "-qm", message]);
}

/// A repository with these files in one commit and a clone of it.
fn pair(files: &[(&str, &str)], init: &[&str]) -> (Computer, Computer) {
    let (a, b) = (computer(), computer());
    git(&a.project, &[&["init", "-q", "-b", "main"], init].concat());
    write(&a.project, files);
    commit(&a.project, "first");
    clone(&a, &b);
    (a, b)
}

fn clone(a: &Computer, b: &Computer) {
    let from = a.project.to_str().unwrap();
    git(&b.project, &["clone", "-q", from, "."]);
    chat(a);
}

/// There and back with nothing done in between: both ends hold what the start held.
async fn round_trip(a: &Computer, b: &Computer) -> MoveLanded {
    let before = state(&a.project);
    let there = move_chat(a, b).await.unwrap();
    assert_eq!(state(there.folder.as_ref()), before);
    let back = move_chat(b, a).await.unwrap();
    assert_eq!(back.place, MovePlace::Returned);
    assert_eq!(Path::new(&back.folder), a.project);
    assert_eq!(state(&a.project), before);
    there
}

/// A submodule of the first computer, checked out from a repository of its own.
fn with_submodule() -> (Computer, Computer) {
    let (a, b) = (computer(), computer());
    let library = a.profile.join("library");
    write(&library, &[("lib.txt", "lib\n")]);
    git(&library, &["init", "-q", "-b", "main"]);
    commit(&library, "lib");
    git(&a.project, &["init", "-q", "-b", "main"]);
    let from = library.to_str().unwrap();
    let add = ["-c", "protocol.file.allow=always", "submodule", "add", "-q"];
    git(&a.project, &[&add[..], &[from, "lib"]].concat());
    git(&a.project, &["commit", "-qm", "first"]);
    clone(&a, &b);
    (a, b)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_clean_submodule_travels_as_the_commit_it_points_at() {
    let (a, b) = with_submodule();
    write(&a.project, &[("note", "n\n")]);
    let there = move_chat(&a, &b).await.unwrap();
    let recorded = |folder: &Path| git(folder, &["ls-files", "-s", "lib"]);
    assert_eq!(recorded(there.folder.as_ref()), recorded(&a.project));
    move_chat(&b, &a).await.unwrap();
    assert_eq!(read(&a.project, "lib/lib.txt"), "lib\n");
    assert_eq!(read(&a.project, "note"), "n\n");
    assert_eq!(branch(&a.project), "main");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_submodule_with_a_commit_that_exists_only_here_keeps_the_chat_here() {
    let (a, b) = with_submodule();
    let inside = a.project.join("lib");
    write(&inside, &[("lib.txt", "changed\n")]);
    commit(&inside, "only here");
    let refused = carry(&a, &b, &move_id()).await.unwrap_err();
    assert_eq!(refusal_code(&refused), Some("submodule"));
    assert_eq!(read(&inside, "lib.txt"), "changed\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_lfs_file_leaves_only_when_a_remote_holds_its_content() {
    let pointer = |digit: &str| {
        let hash = digit.repeat(64);
        format!("version https://git-lfs.github.com/spec/v1\noid sha256:{hash}\nsize 5\n")
    };
    let tracked = (".gitattributes", "*.bin filter=lfs -text\n");
    let set_up = std::process::Command::new("git")
        .args(["config", "--get", "filter.lfs.clean"])
        .status()
        .unwrap();
    // Without git-lfs the pointer is an ordinary file.
    if !set_up.success() {
        let (a, b) = pair(&[tracked, ("old.bin", &pointer("a"))], &[]);
        write(&a.project, &[("new.bin", &pointer("a"))]);
        round_trip(&a, &b).await;
        assert_eq!(read(&a.project, "new.bin"), pointer("a"));
    }

    let (a, b) = pair(&[tracked], &[]);
    git(&a.project, &["config", "filter.lfs.clean", "cat"]);
    // The git-lfs of this computer stays out of it.
    git(&a.project, &["config", "filter.lfs.process", ""]);
    git(&a.project, &["config", "filter.lfs.required", "false"]);
    write(&a.project, &[("new.bin", &pointer("b"))]);
    let refused = carry(&a, &b, &move_id()).await.unwrap_err();
    assert_eq!(
        refused.message,
        "new.bin is in Git LFS and only on this computer."
    );
    // Held by a remote under another name and no longer at its tip: it is held all the same.
    commit(&a.project, "pointer");
    git(&a.project, &["mv", "new.bin", "moved.bin"]);
    commit(&a.project, "renamed");
    git(
        &a.project,
        &["update-ref", "refs/remotes/origin/main", "HEAD"],
    );
    write(&a.project, &[("again.bin", &pointer("b"))]);
    carry(&a, &b, &move_id()).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sparse_checkout_gets_back_what_was_done_outside_it() {
    let (a, b) = pair(&[("in/file", "in\n"), ("out/file", "out\n")], &[]);
    git(&a.project, &["sparse-checkout", "set", "in"]);
    write(&a.project, &[("in/file", "changed here\n")]);
    let there = move_chat(&a, &b).await.unwrap();
    assert_eq!(read(&there.folder, "in/file"), "changed here\n");
    assert_eq!(read(&there.folder, "out/file"), "out\n");
    let status = git(there.folder.as_ref(), &["status", "--porcelain"]);
    assert_eq!(status, " M in/file\n");

    write(&there.folder, &[("out/file", "changed there\n")]);
    let back = move_chat(&b, &a).await.unwrap();
    assert_eq!(back.place, MovePlace::Returned);
    assert_eq!(read(&a.project, "in/file"), "changed here\n");
    assert_eq!(read(&a.project, "out/file"), "changed there\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_detached_head_and_a_sha_256_repository_travel_both_ways() {
    for (init, detached) in [(&[][..], true), (&["--object-format=sha256"][..], false)] {
        let (a, b) = pair(&[("one", "1\n")], init);
        if detached {
            git(&a.project, &["checkout", "-q", "--detach"]);
        }
        write(&a.project, &[("one", "changed\n")]);
        round_trip(&a, &b).await;
        assert_eq!(branch(&a.project), if detached { "HEAD" } else { "main" });
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn commits_made_there_come_back_to_the_branch_the_work_was_on() {
    let (a, b) = pair(&[("one", "1\n")], &[]);
    let there = move_chat(&a, &b).await.unwrap();
    write(&there.folder, &[("one", "committed there\n")]);
    git(there.folder.as_ref(), &["commit", "-qam", "there"]);

    let back = move_chat(&b, &a).await.unwrap();
    assert_eq!(back.place, MovePlace::Returned);
    assert_eq!(back.branch.as_deref(), Some("main"));
    assert_eq!(branch(&a.project), "main");
    assert_eq!(git(&a.project, &["log", "-1", "--format=%s"]), "there\n");

    // Out and home once more: the same copy over there takes it.
    write(&a.project, &[("one", "again\n")]);
    let again = move_chat(&a, &b).await.unwrap();
    assert_eq!(again.place, MovePlace::Returned);
    assert_eq!(again.folder, there.folder);
    assert_eq!(read(&there.folder, "one"), "again\n");
    assert_eq!(b.sandboxes.list().await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_leaves_from_a_sandbox_and_returns_into_it() {
    let (a, b) = pair(&[("one", "1\n")], &[]);
    let owner = SandboxOwner {
        kind: SandboxOwnerKind::Chat,
        label: "t".to_owned(),
        session_id: Some(SESSION.to_owned()),
    };
    let sandbox = a.sandboxes.create(NewSandbox::new(owner)).await.unwrap();
    let folder = sandbox.record.path;
    write(&folder, &[("one", "in the sandbox\n")]);
    let main = state(&a.project);

    let there = move_chat(&a, &b).await.unwrap();
    assert_eq!(read(&there.folder, "one"), "in the sandbox\n");
    write(&there.folder, &[("one", "from there\n")]);
    let back = move_chat(&b, &a).await.unwrap();
    assert_eq!((back.place, &back.folder), (MovePlace::Returned, &folder));
    assert_eq!(read(&folder, "one"), "from there\n");
    assert_eq!(state(&a.project), main);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_branch_that_moved_on_over_there_is_left_alone() {
    let (a, b) = pair(&[("one", "1\n")], &[]);
    for computer in [&a, &b] {
        git(&computer.project, &["checkout", "-qb", "feature"]);
    }
    write(&b.project, &[("theirs", "t\n")]);
    commit(&b.project, "theirs");
    git(&b.project, &["checkout", "-q", "main"]);
    let theirs = git(&b.project, &["rev-parse", "feature"]);
    write(&a.project, &[("one", "mine\n")]);
    git(&a.project, &["commit", "-qam", "mine"]);

    let there = move_chat(&a, &b).await.unwrap();
    assert!(there.branch.unwrap().starts_with("flecten/"));
    assert_eq!(git(&b.project, &["rev-parse", "feature"]), theirs);
    assert_eq!(read(&there.folder, "one"), "mine\n");
    let back = move_chat(&b, &a).await.unwrap();
    assert_eq!(back.place, MovePlace::Returned);
    assert_eq!(back.branch.as_deref(), Some("feature"));
    assert_eq!(branch(&a.project), "feature");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn forced_staged_linked_and_deleted_files_arrive_as_they_are() {
    let files = [
        (".gitignore", "*.log\n"),
        ("one", "1\n"),
        ("two", "2\n"),
        ("Name", "upper\n"),
    ];
    let (a, b) = pair(&files, &[]);
    write(&a.project, &[("kept.log", "forced\n"), ("two", "staged\n")]);
    git(&a.project, &["add", "-f", "kept.log", "two"]);
    write(&a.project, &[("two", "working\n")]);
    std::os::unix::fs::symlink("one", a.project.join("link")).unwrap();
    if cfg!(target_os = "linux") {
        write(&a.project, &[("name", "lower\n")]);
    }
    let there = round_trip(&a, &b).await;
    for folder in [Path::new(&there.folder), &a.project] {
        let link = fs::read_link(folder.join("link")).unwrap();
        assert_eq!(link, Path::new("one"));
        assert_eq!(git(folder, &["show", ":two"]), "staged\n");
        assert_eq!(read(folder, "two"), "working\n");
        assert_eq!(read(folder, "kept.log"), "forced\n");
        assert_eq!(read(folder, "Name"), "upper\n");
        if cfg!(target_os = "linux") {
            assert_eq!(read(folder, "name"), "lower\n");
        }
    }

    let (a, b) = pair(&[("one", "1\n"), ("two", "2\n")], &[]);
    git(&a.project, &["rm", "-q", "one"]);
    fs::remove_file(a.project.join("two")).unwrap();
    let there = round_trip(&a, &b).await;
    for folder in [Path::new(&there.folder), &a.project] {
        assert!(!folder.join("one").exists() && !folder.join("two").exists());
    }
}
