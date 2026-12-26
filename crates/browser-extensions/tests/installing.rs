//! Browsers fetched in parts from a server on this machine.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::get;
use fl_base::{Abort, hash};
use fl_browser_extensions::{
    CamoufoxBuild, InstallProgress, Installer, OnProgress, camoufox_build, parse_chrome_versions,
    read_zip_index,
};

use crate::fixtures::*;

async fn part(State(data): State<Arc<Vec<u8>>>, headers: HeaderMap) -> impl IntoResponse {
    let range = headers[header::RANGE].to_str().unwrap();
    let (from, to) = range
        .strip_prefix("bytes=")
        .unwrap()
        .split_once('-')
        .unwrap();
    let (from, to): (usize, usize) = (from.parse().unwrap(), to.parse().unwrap());
    let to = to.min(data.len() - 1);
    let total = format!("bytes {from}-{to}/{}", data.len());
    (
        StatusCode::PARTIAL_CONTENT,
        [(header::CONTENT_RANGE, total)],
        data[from..=to].to_vec(),
    )
}

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

async fn serving(data: Vec<u8>) -> String {
    let app = Router::new()
        .route("/a.zip", get(part))
        .with_state(Arc::new(data));
    format!("{}/a.zip", serve(app).await)
}

fn silent() -> OnProgress {
    Arc::new(|_| {})
}

fn build(url: String, data: &[u8]) -> CamoufoxBuild {
    let central = read_central(data);
    CamoufoxBuild {
        url,
        size: data.len() as u64,
        sha256: hash::sha256_hex(central),
        binary: "bin/run",
        fonts: "fonts",
    }
}

fn read_central(data: &[u8]) -> &[u8] {
    let end = data.len() - 22;
    let number = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize;
    let (length, start) = (number(end + 12), number(end + 16));
    &data[start..start + length]
}

fn release(extra: &[Entry]) -> Vec<u8> {
    let mut entries = vec![
        Entry {
            mode: 0o100_755,
            deflate: true,
            ..file("bin/run", &"go".repeat(5_000))
        },
        file("fonts/a.ttf", "font"),
        Entry {
            mode: 0o120_777,
            ..file("start", "bin/run")
        },
    ];
    entries.extend_from_slice(extra);
    archive(&entries)
}

#[cfg(unix)]
#[tokio::test]
async fn a_release_is_unpacked_without_its_fonts_and_only_when_it_is_the_pinned_one() {
    use std::os::unix::fs::PermissionsExt;
    let temp = Temp::new();
    let data = release(&[]);
    let pinned = build(serving(data.clone()).await, &data);
    let installer = Installer::new(temp.0.clone());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let keep = seen.clone();
    let progress: OnProgress = Arc::new(move |p: InstallProgress| keep.lock().unwrap().push(p));
    let mut wrong = pinned.clone();
    wrong.sha256 = "0".repeat(64);
    let error = installer
        .camoufox_release(wrong, &Abort::new(), silent())
        .await
        .unwrap_err();
    assert!(error.message.contains("does not match the pinned build"));
    let binary = installer
        .camoufox_release(pinned, &Abort::new(), progress)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(&binary).unwrap(),
        "go".repeat(5_000)
    );
    assert_eq!(
        std::fs::metadata(&binary).unwrap().permissions().mode() & 0o777,
        0o755
    );
    let root = binary.parent().unwrap().parent().unwrap();
    assert_eq!(std::fs::read_dir(root.join("fonts")).unwrap().count(), 0);
    assert_eq!(
        std::fs::read_link(root.join("start")).unwrap().to_str(),
        Some("bin/run")
    );
    let last = seen.lock().unwrap().last().cloned().unwrap();
    assert!(last.received == last.total && last.name == "Camoufox");
}

#[tokio::test]
async fn a_bad_release_leaves_nothing_behind() {
    for (extra, expected) in [
        (file("../../out", "1"), "Unsafe path"),
        (
            Entry {
                mode: 0o120_777,
                ..file("bad", "../../x")
            },
            "Unsafe link",
        ),
        (
            Entry {
                size: Some(3),
                deflate: true,
                ..file("bomb", &"x".repeat(9_000))
            },
            "Damaged",
        ),
    ] {
        let temp = Temp::new();
        let data = release(&[extra]);
        let pinned = build(serving(data.clone()).await, &data);
        let error = Installer::new(temp.0.clone())
            .camoufox_release(pinned, &Abort::new(), silent())
            .await
            .unwrap_err();
        assert!(error.message.contains(expected), "{}", error.message);
        let left = std::fs::read_dir(temp.0.join("camoufox")).unwrap();
        assert_eq!(left.count(), 0);
        assert!(!temp.0.join("out").exists());
    }
}

#[tokio::test]
async fn an_index_that_claims_too_much_is_refused() {
    let data = release(&[]);
    let end = data.len() - 22;
    // A central directory that reaches past the file, and one larger than any real one.
    for length in [data.len() as u32, 0x0200_0000] {
        let mut bad = data.clone();
        bad[end + 12..end + 16].copy_from_slice(&length.to_le_bytes());
        let error = read_zip_index(&serving(bad).await, &Abort::new())
            .await
            .unwrap_err();
        assert!(
            error.message.starts_with("Damaged zip index"),
            "{}",
            error.message
        );
    }
    // An entry that claims more than 1 GB unpacked.
    let huge = release(&[Entry {
        size: Some(u32::MAX - 1),
        ..file("huge", "x")
    }]);
    let error = read_zip_index(&serving(huge).await, &Abort::new())
        .await
        .unwrap_err();
    assert!(error.message.starts_with("Damaged zip index"));
    let app = Router::new().route("/a.zip", get(|| async { "whole file" }));
    let whole = format!("{}/a.zip", serve(app).await);
    let error = read_zip_index(&whole, &Abort::new()).await.unwrap_err();
    assert!(error.message.contains("HTTP 200 for a part"));
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[tokio::test]
async fn chrome_for_testing_is_downloaded_once() {
    let temp = Temp::new();
    let zip = archive(&[Entry {
        mode: 0o100_755,
        ..file("chrome-linux64/chrome", "bin")
    }]);
    let url = serving(zip).await;
    let list = format!(
        r#"{{"channels":{{"Stable":{{"version":"1.2.3","downloads":{{"chrome":[{{"platform":"linux64","url":"{url}"}}]}}}}}}}}"#
    );
    let app = Router::new().route("/v", get(move || async move { list }));
    let mut installer = Installer::new(temp.0.clone());
    installer.versions_url = format!("{}/v", serve(app).await);
    let found = installer
        .chrome_download(&Abort::new(), silent())
        .await
        .unwrap();
    assert_eq!(found, temp.0.join("chrome/1.2.3/chrome-linux64/chrome"));
    installer.versions_url = "http://unused.invalid".into();
    assert_eq!(
        installer
            .chrome_download(&Abort::new(), silent())
            .await
            .unwrap(),
        found
    );
}

#[test]
fn a_version_is_a_folder_name_and_the_builds_are_pinned() {
    let list = |version: &str| {
        format!(
            r#"{{"channels":{{"Stable":{{"version":"{version}","downloads":{{"chrome":[]}}}}}}}}"#
        )
    };
    for version in ["..", "1/../..", "1.", ""] {
        let error = parse_chrome_versions(&list(version), "linux64").unwrap_err();
        assert!(error.message.contains("unusable version"), "{version}");
    }
    let windows = camoufox_build("windows", "aarch64").unwrap();
    assert!(windows.url.ends_with("win.x86_64.zip") && windows.binary == "camoucat.exe");
    assert!(camoufox_build("freebsd", "x86_64").is_none());
}
