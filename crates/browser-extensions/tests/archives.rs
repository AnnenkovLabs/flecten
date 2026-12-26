//! The limits on what an archive may hold and where it may write or link.

use std::fs;

use fl_base::Abort;
use fl_browser_extensions::{Choice, Link, entry_path, place_links};

use crate::fixtures::*;

#[tokio::test]
async fn an_archive_is_held_to_its_limits() {
    let start = file("manifest.json", &manifest(""));
    let with = |entry: Entry| vec![start.clone(), entry];
    let mut many = vec![start.clone()];
    many.extend((0..20_000).map(|at| file(&format!("{at}/"), "")));
    let huge = Entry {
        size: Some(301 * 1024 * 1024),
        ..file("big", "x")
    };
    let bomb = Entry {
        size: Some(10),
        deflate: true,
        ..file("bomb", &"x".repeat(100_000))
    };
    let link = Entry {
        mode: 0o120_777,
        ..file("link", "/etc/passwd")
    };
    let cases = [
        (many, "too many files"),
        (with(huge), "more than 300 MB"),
        (with(bomb), "Damaged file in the archive: bomb"),
        (with(link), "holds a link: link"),
        (with(file("/abs/out", "1")), "Unsafe path"),
        (with(file("a/../..", "1")), "Unsafe path"),
    ];
    for (entries, expected) in cases {
        let (temp, signer) = (Temp::new(), Signer::new());
        let package = signer.crx(&archive(&entries));
        let extensions = open(&temp.0, move |_| package.clone());
        let error = extensions
            .install(&signer.id, &Abort::new(), Choice::default())
            .await
            .unwrap_err();
        assert!(
            error.message.contains(expected),
            "{expected}: {}",
            error.message
        );
    }
}

#[test]
fn an_entry_stays_under_the_target() {
    let target = std::path::Path::new("/t/app");
    assert_eq!(
        entry_path(target, "a/./b/../c").unwrap(),
        target.join("a/c")
    );
    for name in ["../app2/x", "/etc/passwd", "a/../..", "."] {
        assert!(entry_path(target, name).is_err(), "{name}");
    }
}

#[cfg(unix)]
fn tree() -> (Temp, std::path::PathBuf) {
    let base = Temp::new();
    let root = base.0.join("app");
    fs::create_dir_all(root.join("a/b/c")).unwrap();
    fs::create_dir_all(root.join("Versions/1")).unwrap();
    fs::create_dir_all(base.0.join("app2")).unwrap();
    fs::write(root.join("Versions/1/run"), "ok").unwrap();
    fs::write(base.0.join("app2/file"), "outside").unwrap();
    (base, root)
}

#[cfg(unix)]
fn link(root: &std::path::Path, path: &str, to: &str) -> Link {
    Link {
        path: root.join(path),
        to: to.into(),
    }
}

#[cfg(unix)]
#[test]
fn links_inside_the_archive_work_also_through_one_another() {
    let (_base, root) = tree();
    let links = [
        link(&root, "run", "Versions/Current/run"),
        link(&root, "Versions/Current", "1"),
    ];
    place_links(&root, &links).unwrap();
    assert_eq!(fs::read_to_string(root.join("run")).unwrap(), "ok");
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_archive_is_refused_before_any_link_is_made() {
    for to in ["../app2/file", "/etc/passwd", "..", "."] {
        let (_base, root) = tree();
        let links = [
            link(&root, "good", "Versions/1/run"),
            link(&root, "bad", to),
        ];
        let error = place_links(&root, &links).unwrap_err();
        assert_eq!(error.message, "Unsafe link in the zip: bad");
        assert!(fs::read_link(root.join("good")).is_err());
    }
}

#[cfg(unix)]
#[test]
fn a_link_that_leaves_through_another_link_is_refused() {
    let (_base, root) = tree();
    let links = [
        link(&root, "a/b/c/up", "../../../Versions"),
        link(&root, "bad", "a/b/c/up/../../app2/file"),
    ];
    let error = place_links(&root, &links).unwrap_err();
    assert_eq!(error.message, "Unsafe link in the zip: bad");
}

#[tokio::test]
async fn a_folder_is_read_within_limits() {
    let temp = Temp::new();
    let folder = temp.0.join("f");
    fs::create_dir_all(&folder).unwrap();
    let write = |name: &str, data: Vec<u8>| fs::write(folder.join(name), data).unwrap();
    let extensions = open(&temp.0.join("p"), |_| unreachable!());
    let from = folder.to_string_lossy().into_owned();
    let inspect = || extensions.inspect(&from, &Abort::new());
    // An icon past 200 000 characters and a message file past 4 MB are left out.
    write("icon.png", vec![0; 150_001]);
    fs::create_dir_all(folder.join("_locales/en")).unwrap();
    let message = format!(r#"{{"title":{{"message":"{}"}}}}"#, "x".repeat(4 << 20));
    write("_locales/en/messages.json", message.into_bytes());
    let text = manifest(r#""default_locale":"en","icons":{"16":"icon.png"}"#);
    write("manifest.json", text.into_bytes());
    let seen = inspect().await.unwrap().extension;
    assert_eq!((seen.name.as_str(), seen.icon), ("title", None));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(".", folder.join("again")).unwrap();
        let error = inspect().await.err().unwrap();
        assert_eq!(error.message, "The folder is nested too deeply.");
    }
}
