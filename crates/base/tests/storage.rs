use std::fs;
use std::path::Path;

use fl_base::fs::{
    AppendFile, EntryKind, Visit, WalkLimits, create_dir_durable, open_regular, read_bounded,
    read_optional, read_start, read_text, walk, write_atomic, write_atomic_sync,
};
use fl_base::testing::temp_dir;
use fl_base::{Abort, codes};

fn names(path: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    std::os::unix::fs::PermissionsExt::mode(&fs::metadata(path).unwrap().permissions()) & 0o777
}

#[tokio::test]
async fn an_atomic_write_replaces_the_whole_file_and_leaves_nothing_else() {
    let dir = temp_dir();
    let path = dir.join("new/deep/file.json");
    write_atomic(&path, b"first".to_vec(), None, &Abort::new())
        .await
        .unwrap();
    write_atomic(&path, b"2".to_vec(), Some(0o600), &Abort::new())
        .await
        .unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"2");
    #[cfg(unix)]
    assert_eq!(mode(&path), 0o600);

    let stopped = Abort::new();
    stopped.cancel();
    assert!(
        write_atomic(&path, b"3".to_vec(), None, &stopped)
            .await
            .unwrap_err()
            .is_cancelled()
    );
    let folder = path.with_file_name("folder");
    fs::create_dir_all(folder.join("inner")).unwrap();
    assert!(write_atomic_sync(&folder, b"4", None).is_err());
    assert_eq!(names(path.parent().unwrap()), ["file.json", "folder"]);
    assert_eq!(fs::read(&path).unwrap(), b"2");
}

#[test]
fn the_longest_file_name_can_be_written() {
    let dir = temp_dir();
    let name = "ж".repeat(127);
    write_atomic_sync(&dir.join(&name), b"x", None).unwrap();
    assert_eq!(names(&dir), [name]);
}

#[test]
fn a_log_grows_by_whole_lines() {
    let dir = temp_dir();
    let path = dir.join("logs/events.jsonl");
    let mut log = AppendFile::open(&path, Some(0o600)).unwrap();
    log.end_line().unwrap();
    log.append(b"one\n", true).unwrap();
    log.append(b"torn", false).unwrap();
    drop(log);
    let mut log = AppendFile::open(&path, Some(0o600)).unwrap();
    log.end_line().unwrap();
    log.end_line().unwrap();
    log.append(b"two\n", true).unwrap();
    assert_eq!(
        (fs::read(&path).unwrap().as_slice(), log.len()),
        (&b"one\ntorn\ntwo\n"[..], 13)
    );
    #[cfg(unix)]
    assert_eq!(mode(&path), 0o600);
}

#[test]
fn reads_have_limits() {
    let dir = temp_dir();
    let path = dir.join("file");
    fs::write(&path, b"ab\xffcd").unwrap();
    assert_eq!(read_text(&path, 5).unwrap(), "ab\u{fffd}cd");
    assert_eq!(read_bounded(&path, 4).unwrap_err().code, codes::TOO_LARGE);
    assert_eq!(read_start(&path, 2).unwrap(), (b"ab".to_vec(), true));
    assert_eq!(read_start(&path, 5).unwrap(), (b"ab\xffcd".to_vec(), false));
    assert_eq!(read_optional(&dir.join("none"), 5).unwrap(), None);
    assert!(open_regular(&path).is_ok());
    assert_eq!(open_regular(&dir).unwrap_err().code, codes::NOT_A_FILE);
    assert_eq!(
        open_regular(&dir.join("none")).unwrap_err().code,
        codes::NOT_FOUND
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&path, dir.join("link")).unwrap();
        assert_eq!(
            open_regular(&dir.join("link")).unwrap_err().code,
            codes::NOT_A_FILE
        );
    }
}

#[cfg(unix)]
#[test]
fn new_folders_get_their_mode_and_old_ones_keep_theirs() {
    let dir = temp_dir();
    let before = mode(&dir);
    create_dir_durable(&dir.join("a/b"), Some(0o700)).unwrap();
    create_dir_durable(&dir.join("a/b"), Some(0o700)).unwrap();
    assert_eq!(
        (mode(&dir), mode(&dir.join("a")), mode(&dir.join("a/b"))),
        (before, 0o700, 0o700)
    );
    fs::write(dir.join("file"), "").unwrap();
    assert!(create_dir_durable(&dir.join("file"), None).is_err());
}

#[cfg(unix)]
#[test]
fn a_walk_is_sorted_limited_and_follows_no_links() {
    let dir = temp_dir();
    for path in ["b/deep/x", "a/one", "node_modules/m", "Z", "c"] {
        create_dir_durable(dir.join(path).parent().unwrap(), None).unwrap();
        fs::write(dir.join(path), "").unwrap();
    }
    std::os::unix::fs::symlink(&*dir, dir.join("loop")).unwrap();
    let visit = |depth, entries| {
        let mut seen = Vec::new();
        let limits = WalkLimits { depth, entries };
        let limited = walk(&dir, limits, &Abort::new(), &mut |entry| {
            assert_eq!(entry.kind == EntryKind::Symlink, entry.name == "loop");
            seen.push(entry.relative.clone());
            if entry.name == "node_modules" {
                Visit::Skip
            } else {
                Visit::Continue
            }
        });
        (seen, limited.unwrap())
    };
    let all = [
        "a",
        "b",
        "c",
        "loop",
        "node_modules",
        "Z",
        "a/one",
        "b/deep",
        "b/deep/x",
    ];
    assert_eq!(visit(9, 99), (all.map(String::from).to_vec(), false));
    assert_eq!(
        visit(1, 99),
        (all[..8].iter().map(|name| name.to_string()).collect(), true)
    );
    assert_eq!(visit(9, 2), (vec!["a".to_owned(), "b".to_owned()], true));
}
