//! What the editor may save, and which viewer a file opens in.

use std::path::Path;

use fl_base::testing::temp_dir;
use fl_workspace::{PREVIEW_BYTES, preview_file, save_project_file};
use serde_json::{Value, json};

use crate::files::write;

/// Path, content, viewer, type and whether it is no text.
type Shown = (
    &'static str,
    &'static [u8],
    &'static str,
    Option<&'static str>,
    bool,
);

async fn save(root: &Path, path: &str, text: Value, hash: &str) -> Result<String, String> {
    let request = json!({ "path": path, "text": text, "expectedHash": hash });
    let saved = save_project_file(root.to_owned(), request).await;
    saved.map(|file| file.text).map_err(|error| error.message)
}

#[tokio::test]
async fn an_emptied_script_keeps_its_mark_and_its_mode() {
    let folder = temp_dir();
    let script = folder.join("run.sh");
    write(&folder, "run.sh", "\u{feff}echo hello\r\n");
    #[cfg(unix)]
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let open = preview_file(folder.to_path_buf(), "run.sh".into())
        .await
        .unwrap();
    assert_eq!(open.text, "echo hello\r\n");
    assert_eq!(
        save(&folder, "run.sh", json!(""), &open.hash.unwrap())
            .await
            .unwrap(),
        ""
    );
    assert_eq!(std::fs::read(&script).unwrap(), "\u{feff}".as_bytes());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&script).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }
}

#[tokio::test]
async fn of_two_saves_at_once_one_wins() {
    let folder = temp_dir();
    write(&folder, "a.ts", "one\n");
    let hash = preview_file(folder.to_path_buf(), "a.ts".into())
        .await
        .unwrap()
        .hash
        .unwrap();
    let (first, second) = tokio::join!(
        save(&folder, "a.ts", json!("first\n"), &hash),
        save(&folder, "a.ts", json!("second\n"), &hash)
    );
    assert!(first.is_ok() != second.is_ok(), "{first:?} {second:?}");
    assert_eq!(
        std::fs::read_to_string(folder.join("a.ts")).unwrap(),
        first.or(second).unwrap()
    );
}

#[tokio::test]
async fn a_file_that_is_not_shown_whole_is_never_saved() {
    let folder = temp_dir();
    let zeros = "0".repeat(64);
    let cases: [(&str, Vec<u8>); 6] = [
        (
            "secret.txt",
            b"token ghp_abcdefghijklmnopqrstuvwxyz0123456789\n".into(),
        ),
        ("binary.dat", vec![1, 0, 2]),
        ("invalid.txt", vec![0xff, 0xfa]),
        ("utf16.txt", vec![0xff, 0xfe, 65, 0]),
        ("large.txt", vec![b'x'; PREVIEW_BYTES + 1]),
        (".flecten/log.txt", b"internal\n".into()),
    ];
    for (path, bytes) in cases {
        write(&folder, path, &bytes);
        let shown = preview_file(folder.to_path_buf(), path.into())
            .await
            .unwrap();
        assert!(
            shown.hash.is_none() && shown.read_only_reason.is_some(),
            "{path}"
        );
        assert!(
            save(&folder, path, json!("changed"), &zeros).await.is_err(),
            "{path}"
        );
        assert_eq!(std::fs::read(folder.join(path)).unwrap(), bytes, "{path}");
    }
    write(&folder, "a.ts", "");
    for (text, hash, message) in [
        (json!(7), zeros.as_str(), "Invalid file save"),
        (json!(""), "wrong", "Invalid file save"),
        (json!("я".repeat(PREVIEW_BYTES)), &zeros, "512 KB"),
    ] {
        let error = save(&folder, "a.ts", text, hash).await.unwrap_err();
        assert!(error.contains(message), "{error}");
    }
    #[cfg(unix)]
    {
        let outside = temp_dir();
        write(&outside, "own.txt", "safe");
        std::os::unix::fs::symlink(outside.join("own.txt"), folder.join("link.txt")).unwrap();
        let error = save(&folder, "link.txt", json!("no"), &zeros)
            .await
            .unwrap_err();
        assert!(error.contains("outside the project"), "{error}");
        assert_eq!(
            std::fs::read_to_string(outside.join("own.txt")).unwrap(),
            "safe"
        );
    }
}

#[tokio::test]
async fn a_file_opens_in_the_viewer_of_its_kind() {
    let folder = temp_dir();
    let cases: [Shown; 5] = [
        (
            "manual.pdf",
            b"%PDF-1.7\n1 0 obj\n",
            "pdf",
            Some("application/pdf"),
            true,
        ),
        ("store.bin", b"SQLite format 3\0rest", "sqlite", None, true),
        (
            "demo.mp4",
            &[0, 0, 0, 24, 0x66, 0x74, 0x79, 0x70],
            "video",
            Some("video/mp4"),
            true,
        ),
        (
            "logo.svg",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>\n",
            "svg",
            None,
            false,
        ),
        ("rows.csv", b"a,b\n1,2\n", "csv", None, false),
    ];
    for (path, bytes, kind, mime, binary) in cases {
        write(&folder, path, bytes);
        let shown = preview_file(folder.to_path_buf(), path.into())
            .await
            .unwrap();
        let shown = serde_json::to_value(shown).unwrap();
        assert_eq!(
            (&shown["kind"], &shown["binary"]),
            (&json!(kind), &json!(binary)),
            "{path}"
        );
        assert!(mime.is_none_or(|mime| shown["mime"] == mime), "{shown}");
        assert_eq!(shown["hash"].is_string(), !binary, "{path}");
    }
    // The output of a tool is opened by its full path.
    let log = ".flecten/sessions/s1/logs/bash-1.log";
    write(
        &folder,
        log,
        "token ghp_abcdefghijklmnopqrstuvwxyz0123456789\nok\n",
    );
    let shown = preview_file(folder.to_path_buf(), folder.join(log).display().to_string())
        .await
        .unwrap();
    assert_eq!((shown.path.as_str(), shown.truncated), (log, false));
    assert!(
        shown.text.ends_with("ok\n") && !shown.text.contains("ghp_abcdefg"),
        "{}",
        shown.text
    );

    write(&folder, ".flecten-migration/v1/state.json", "{}");
    std::fs::create_dir(folder.join("dir")).unwrap();
    for (path, message) in [
        (
            ".flecten-migration/v1/state.json",
            "protected file cannot be previewed",
        ),
        ("dir", "not a regular file"),
        ("../gone.txt", ""),
    ] {
        let error = preview_file(folder.to_path_buf(), path.into())
            .await
            .unwrap_err()
            .message;
        assert!(error.contains(message), "{path}: {error}");
    }
}
