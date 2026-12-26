use std::fs;
use std::path::Path;

use fl_base::{Abort, Error};
use fl_move::{SettleOutcome, land_package, landed_move, read_mark, refusal_code};
use fl_proto_services::moves::{MoveMarkState, MovePlace};

use crate::support::*;

fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_arrives_with_its_changes_once_and_returns_into_the_folder_it_left() {
    let (a, b) = clones();
    chat(&a);
    let before = state(&a.project);
    let id = move_id();
    let manifest = carry(&a, &b, &id).await.unwrap();
    let land = || land_package(land_host(&b), manifest.clone(), Abort::new(), None);
    let landed = land().await.unwrap();
    settle(&a, &id, SettleOutcome::Left).await.unwrap();

    // `main` is checked out there, so the work has a branch and a copy of its own.
    assert_eq!(landed.place, MovePlace::Sandbox);
    let folder = Path::new(&landed.folder);
    assert!(landed.branch.as_deref().unwrap().starts_with("flecten/"));
    assert_eq!(state(folder), before);
    assert_eq!(state(&a.project), before);
    assert_eq!(land().await.unwrap(), landed);
    assert_eq!(b.sandboxes.list().await.len(), 1);
    let mark = read_mark(&b.project, SESSION).unwrap().unwrap();
    assert_eq!(mark.kept.mark.state, MoveMarkState::Arrived);
    let mark = read_mark(&a.project, SESSION).unwrap().unwrap();
    assert_eq!(mark.kept.mark.state, MoveMarkState::Left);

    fs::write(folder.join("two"), "2 from there\n").unwrap();
    let back = move_chat(&b, &a).await.unwrap();
    assert_eq!(back.place, MovePlace::Returned);
    assert_eq!(Path::new(&back.folder), a.project);
    assert_eq!(state(&a.project), state(folder));

    // An edit made here meanwhile sends the next return into a copy and leaves the folder alone.
    let again = move_chat(&a, &b).await.unwrap();
    fs::write(a.project.join("one"), "edited here\n").unwrap();
    let edited = state(&a.project);
    let aside = move_chat(&b, &a).await.unwrap();
    assert_eq!(again.place, MovePlace::Returned);
    assert_eq!(aside.place, MovePlace::Sandbox);
    assert_eq!(state(&a.project), edited);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cut_land_lands_again_and_a_taken_back_one_never_does() {
    let (a, b) = clones();
    chat(&a);
    let id = move_id();
    let manifest = carry(&a, &b, &id).await.unwrap();
    let cut = Box::new(|| Err(Error::internal("power cut")));
    let first = land_package(land_host(&b), manifest.clone(), Abort::new(), Some(cut)).await;
    assert!(first.unwrap_err().message.contains("power cut"));
    // Git that lost its power too leaves the locks of its indexes behind.
    let scratch = fl_move::moves_dir(&b.profile, &id).unwrap().join("scratch");
    fs::create_dir_all(&scratch).unwrap();
    for index in ["plain", "current", "undo"] {
        fs::write(scratch.join(format!("{index}.lock")), "").unwrap();
    }
    let landed = land_package(land_host(&b), manifest.clone(), Abort::new(), None)
        .await
        .unwrap();
    let trees: Vec<_> = b
        .sandboxes
        .list()
        .await
        .into_iter()
        .map(|view| view.record.path)
        .collect();
    assert_eq!(trees, [landed.folder]);
    assert_eq!(
        git(&b.project, &["branch", "--list", "flecten/*"])
            .lines()
            .count(),
        1
    );

    let mut other = manifest;
    other.id = move_id();
    let closed = landed_move(land_host(&b), other.id.clone(), true, Abort::new()).await;
    assert_eq!(closed.unwrap(), None);
    let refused = land_package(land_host(&b), other, Abort::new(), None)
        .await
        .unwrap_err();
    assert_eq!(refusal_code(&refused), Some("closed"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_land_is_taken_back_also_after_its_time_is_up() {
    let (a, b) = clones();
    chat(&a);
    let manifest = carry(&a, &b, &move_id()).await.unwrap();
    let time = Abort::new();
    let stop = time.clone();
    let hook = Box::new(move || {
        stop.cancel();
        Ok(())
    });
    assert!(
        land_package(land_host(&b), manifest, time, Some(hook))
            .await
            .is_err()
    );
    assert!(b.sandboxes.list().await.is_empty());
    assert_eq!(git(&b.project, &["branch", "--list", "flecten/*"]), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_without_git_gets_its_files_back_after_a_cut_return() {
    let (a, b) = (computer(), computer());
    fs::write(a.project.join("notes.txt"), "mine\n").unwrap();
    chat(&a);
    move_chat(&a, &b).await.unwrap();
    fs::write(b.project.join("notes.txt"), "from there\n").unwrap();
    fs::write(b.project.join("more.txt"), "more\n").unwrap();
    let id = move_id();
    let manifest = carry(&b, &a, &id).await.unwrap();
    let cut = Box::new(|| Err(Error::internal("power cut")));
    let first = land_package(land_host(&a), manifest, Abort::new(), Some(cut)).await;
    assert!(first.unwrap_err().message.contains("power cut"));
    assert_eq!(read(a.project.join("notes.txt")), "from there\n");

    let closed = landed_move(land_host(&a), id, true, Abort::new()).await;
    assert_eq!(closed.unwrap(), None);
    assert_eq!(read(a.project.join("notes.txt")), "mine\n");
    assert!(!a.project.join("more.txt").exists());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_land_stopped_while_git_writes_leaves_the_folder_as_it_was() {
    let (a, b) = clones();
    chat(&a);
    let there = move_chat(&a, &b).await.unwrap();
    let there = Path::new(&there.folder);
    fs::write(there.join("one"), "1 from there\n").unwrap();
    fs::write(there.join("new.slow"), "slow\n").unwrap();
    git(there, &["add", "new.slow"]);
    let manifest = carry(&b, &a, &move_id()).await.unwrap();

    // A filter of the person holds git while it has the staging area locked.
    let started = a.profile.join("started");
    let filter = format!(
        "[ -e .git/index.lock ] && touch '{}' && sleep 1; cat",
        started.display()
    );
    git(&a.project, &["config", "filter.slow.clean", &filter]);
    fs::write(
        a.project.join(".git/info/attributes"),
        "*.slow filter=slow\n",
    )
    .unwrap();
    let before = state(&a.project);
    let time = Abort::new();
    let landing = land_package(land_host(&a), manifest.clone(), time.clone(), None);
    let landing = tokio::spawn(landing);
    while !started.exists() && !landing.is_finished() {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert!(started.exists());
    time.cancel();
    assert!(landing.await.unwrap().is_err());
    assert_eq!(state(&a.project), before);

    let landed = land_package(land_host(&a), manifest, Abort::new(), None).await;
    assert_eq!(landed.unwrap().place, MovePlace::Returned);
    assert_eq!(read(a.project.join("new.slow")), "slow\n");
    assert_eq!(read(a.project.join("one")), "1 from there\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_without_git_travels_both_ways_without_dependencies_and_secrets() {
    let (a, b) = (computer(), computer());
    let plain = "plain\nwindows\r\n";
    fs::write(a.project.join("notes.txt"), plain).unwrap();
    fs::create_dir(a.project.join("node_modules")).unwrap();
    fs::write(a.project.join("node_modules/x"), "dep").unwrap();
    fs::write(a.project.join(".env"), "KEY=1\n").unwrap();
    chat(&a);

    let landed = move_chat(&a, &b).await.unwrap();
    assert_eq!(landed.place, MovePlace::Folder);
    assert_eq!(read(b.project.join("notes.txt")), plain);
    assert!(!b.project.join(".env").exists());
    assert!(!b.project.join("node_modules").exists());
    assert!(!a.project.join(".git").exists());

    fs::write(b.project.join("notes.txt"), "from there\n").unwrap();
    let back = move_chat(&b, &a).await.unwrap();
    assert_eq!(back.place, MovePlace::Returned);
    assert_eq!(read(a.project.join("notes.txt")), "from there\n");
    assert_eq!(read(a.project.join(".env")), "KEY=1\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_under_way_and_a_damaged_package_are_refused() {
    let (a, b) = clones();
    chat(&a);
    let id = move_id();
    let manifest = carry(&a, &b, &id).await.unwrap();
    let bundle = fl_move::moves_dir(&b.profile, &id)
        .unwrap()
        .join("code.bundle");
    fs::write(bundle, "broken").unwrap();
    let damaged = land_package(land_host(&b), manifest, Abort::new(), None)
        .await
        .unwrap_err();
    assert_eq!(damaged.message, "code.bundle arrived damaged.");

    settle(&a, &id, SettleOutcome::Stayed).await.unwrap();
    assert_eq!(read_mark(&a.project, SESSION).unwrap(), None);
    let head = git(&a.project, &["rev-parse", "HEAD"]);
    fs::write(a.project.join(".git/MERGE_HEAD"), head).unwrap();
    let merging = carry(&a, &b, &move_id()).await.unwrap_err();
    assert_eq!(refusal_code(&merging), Some("merge"));
}
