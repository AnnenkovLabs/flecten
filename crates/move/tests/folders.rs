//! Folders a chat leaves and comes back to, or gets made for it.

use std::fs;
use std::path::{Path, PathBuf};

use fl_base::Abort;
use fl_base::paths::{ProjectTrust, read_project_index, session_paths};
use fl_move::{SettleOutcome, folder_record, land_package, new_folder, remember_folder};
use fl_proto_services::moves::MovePlace;

use crate::support::*;

fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}

fn commit(folder: &Path, message: &str) {
    git(folder, &["add", "-A", "--", ".", ":(exclude).flecten"]);
    git(folder, &["commit", "-qm", message]);
}

fn last_commit(folder: &Path) -> String {
    git(folder, &["log", "-1", "--format=%s"]).trim().to_owned()
}

/// A folder without Git whose chat is over there, in a repository that was made for it.
async fn away() -> (Computer, Computer) {
    let (a, b) = (computer(), computer());
    fs::write(a.project.join("notes"), "one\n").unwrap();
    fs::write(a.project.join("old"), "old\n").unwrap();
    chat(&a);
    move_chat(&a, &b).await.unwrap();
    (a, b)
}

#[tokio::test]
async fn a_project_in_a_subfolder_arrives_as_that_subfolder_of_the_new_repository() {
    let (mut a, mut b) = (computer(), computer());
    let top = a.project.clone();
    git(
        &top,
        &["init", "-q", "-b", "main", "--object-format=sha256"],
    );
    a.set_project(&top.join("packages/app"));
    fs::write(top.join("top"), "top\n").unwrap();
    fs::write(a.project.join("code"), "1\n").unwrap();
    commit(&top, "first");
    chat(&a);

    let id = move_id();
    let made = b.project.clone();
    // What the daemon does for a chat without a folder there.
    git(&made, &["init", "-q"]);
    remember_folder(&b.profile, &made).await.unwrap();
    let record = folder_record(&b.profile, &id).unwrap();
    fs::create_dir_all(record.parent().unwrap()).unwrap();
    fs::write(record, serde_json::json!({ "cwd": made }).to_string()).unwrap();
    let manifest = carry(&a, &b, &id).await.unwrap();
    let landed = land_package(land_host(&b), manifest, Abort::new(), None)
        .await
        .unwrap();
    settle(&a, &id, SettleOutcome::Left).await.unwrap();
    let there = made.join("packages/app");
    assert_eq!(
        (Path::new(&landed.cwd), Path::new(&landed.folder)),
        (&*there, &*there)
    );
    assert_eq!(read(made.join("top")), "top\n");
    assert_eq!(
        git(&made, &["rev-parse", "--show-object-format"]).trim(),
        "sha256"
    );
    assert!(session_paths(&there, SESSION).unwrap().events.exists());
    assert!(!session_paths(&made, SESSION).unwrap().events.exists());
    let listed = read_project_index(&b.profile).unwrap().projects;
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (&listed[0].path, listed[0].trust),
        (&there, ProjectTrust::Trusted)
    );

    b.set_project(&there);
    fs::write(there.join("code"), "2\n").unwrap();
    let back = move_chat(&b, &a).await.unwrap();
    assert_eq!(
        (back.place, Path::new(&back.folder)),
        (MovePlace::Returned, &*a.project)
    );
    assert_eq!(read(a.project.join("code")), "2\n");
}

#[tokio::test]
async fn a_repository_without_a_commit_comes_back_into_itself() {
    let (a, b) = (computer(), computer());
    git(&a.project, &["init", "-q", "-b", "main"]);
    fs::write(a.project.join("staged"), "s\n").unwrap();
    git(&a.project, &["add", "staged"]);
    chat(&a);
    let staged = |folder: &Path| git(folder, &["status", "--porcelain", "--", "staged"]);
    move_chat(&a, &b).await.unwrap();
    assert_eq!(staged(&b.project), "A  staged\n");
    let back = move_chat(&b, &a).await.unwrap();
    assert_eq!(
        (back.place, Path::new(&back.folder)),
        (MovePlace::Returned, &*a.project)
    );
    assert_eq!(
        git(&a.project, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "main"
    );
    assert_eq!(staged(&a.project), "A  staged\n");
}

#[tokio::test]
async fn commits_made_there_arrive_in_the_unchanged_folder_and_in_it_again() {
    let (a, b) = away().await;
    fs::write(b.project.join("notes"), "committed\n").unwrap();
    git(&b.project, &["checkout", "-qb", "work"]);
    commit(&b.project, "there");
    fs::remove_file(b.project.join("old")).unwrap();
    let back = move_chat(&b, &a).await.unwrap();
    assert_eq!(
        (back.place, Path::new(&back.folder)),
        (MovePlace::Returned, &*a.project)
    );
    assert_eq!(read(a.project.join("notes")), "committed\n");
    assert!(!a.project.join("old").exists() && !a.project.join(".git").exists());

    fs::write(a.project.join("notes"), "here\n").unwrap();
    let again = move_chat(&a, &b).await.unwrap();
    assert_eq!(
        (again.place, Path::new(&again.folder)),
        (MovePlace::Returned, &*b.project)
    );
    assert_eq!(read(b.project.join("notes")), "here\n");
    assert_eq!(last_commit(&b.project), "there");
}

#[tokio::test]
async fn a_folder_without_git_that_was_emptied_there_is_emptied_here() {
    let (a, b) = away().await;
    for file in ["notes", "old"] {
        fs::remove_file(b.project.join(file)).unwrap();
    }
    assert_eq!(move_chat(&b, &a).await.unwrap().place, MovePlace::Returned);
    assert!(!a.project.join("notes").exists());
    assert_eq!(move_chat(&a, &b).await.unwrap().place, MovePlace::Returned);
    assert!(!b.project.join("notes").exists());
}

#[tokio::test]
async fn a_folder_that_changed_meanwhile_stays_and_the_chat_lands_next_to_it() {
    let (a, b) = away().await;
    fs::write(b.project.join("notes"), "from there\n").unwrap();
    commit(&b.project, "there");
    fs::write(a.project.join("notes"), "edited here\n").unwrap();
    assert!(new_folder(&a.project).unwrap().ends_with("project-2"));
    let landed = move_chat(&b, &a).await.unwrap();
    let next: PathBuf = a.project.with_file_name("project-3");
    assert_eq!(landed.place, MovePlace::Folder);
    assert_eq!(
        (Path::new(&landed.cwd), Path::new(&landed.folder)),
        (&*next, &*next)
    );
    assert_eq!(
        (read(next.join("notes")), read(next.join("old"))),
        ("from there\n".into(), "old\n".into())
    );
    assert_eq!(last_commit(&next), "there");
    assert_eq!(read(a.project.join("notes")), "edited here\n");
    assert!(session_paths(&next, SESSION).unwrap().events.exists());
    let listed = read_project_index(&a.profile).unwrap().projects;
    let is_next = |entry: &&fl_base::paths::ProjectEntry| entry.path == next;
    assert_eq!(
        listed.iter().find(is_next).unwrap().trust,
        ProjectTrust::Trusted
    );
}
