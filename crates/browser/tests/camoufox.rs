use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::get;
use fl_base::hash::sha256_hex;
use fl_base::{Abort, BoxFuture, Result};
use fl_browser::{OpenRequest, Programs};
use fl_browser_extensions::{CamoufoxBuild, Installer, OnProgress};
use fl_proto_services::browser_extensions::BrowserMode;

use crate::common::{bench_with, request};

/// A program that is no browser, in an archive of one file.
fn release() -> (Vec<u8>, String) {
    let (name, program) = (b"camoucat-bin", b"#!/bin/sh\nexit 3\n");
    let mut crc = flate2::Crc::new();
    crc.update(program);
    let size = (program.len() as u32).to_le_bytes();
    let mut entry = Vec::new();
    // Version, flags, method, time, date.
    entry.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    entry.extend(crc.sum().to_le_bytes());
    entry.extend(size);
    entry.extend(size);
    entry.extend((name.len() as u16).to_le_bytes());
    entry.extend([0, 0]);
    let mut zip = [b"PK\x03\x04".as_slice(), &entry, name, program].concat();
    let start = (zip.len() as u32).to_le_bytes();
    let mode = (0o100_755_u32 << 16).to_le_bytes();
    let central = [
        b"PK\x01\x02\x14\x03".as_slice(),
        &entry,
        // Comment, disk, inner attributes.
        &[0; 6],
        &mode,
        &[0; 4],
        name,
    ]
    .concat();
    zip.extend(&central);
    zip.extend(b"PK\x05\x06\x00\x00\x00\x00\x01\x00\x01\x00");
    zip.extend((central.len() as u32).to_le_bytes());
    zip.extend(start);
    zip.extend([0, 0]);
    let sum = sha256_hex(&central);
    (zip, sum)
}

fn part(headers: &HeaderMap, data: &[u8]) -> impl IntoResponse + use<> {
    let range = headers[header::RANGE].to_str().unwrap();
    let (from, to) = range[6..].split_once('-').unwrap();
    let from: usize = from.parse().unwrap();
    let to = to.parse().unwrap_or(usize::MAX).min(data.len() - 1);
    let total = format!("bytes {from}-{to}/{}", data.len());
    let headers = [(header::CONTENT_RANGE, total)];
    (
        StatusCode::PARTIAL_CONTENT,
        headers,
        data[from..=to].to_vec(),
    )
}

/// Downloads the made-up release from this machine; Chrome is the one of the machine.
struct Fake(Installer, CamoufoxBuild);

impl Programs for Fake {
    fn camoufox(
        &self,
        signal: &Abort,
        progress: OnProgress,
    ) -> BoxFuture<'static, Result<PathBuf>> {
        self.0.camoufox_release(self.1.clone(), signal, progress)
    }

    fn chrome(&self, signal: &Abort, progress: OnProgress) -> BoxFuture<'static, Result<PathBuf>> {
        self.0.chrome(signal, progress)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_camoufox_that_does_not_start_gives_way_to_chrome() {
    let (zip, sha256) = release();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/a.zip", listener.local_addr().unwrap());
    let size = zip.len() as u64;
    let app = Router::new().route(
        "/a.zip",
        get(async move |headers: HeaderMap| part(&headers, &zip)),
    );
    tokio::spawn(async move { axum::serve(listener, app).await });
    let build = CamoufoxBuild {
        url,
        size,
        sha256,
        binary: "camoucat-bin",
        fonts: "fonts",
    };
    let fake = |options: &mut fl_browser::BrowserOptions| {
        let installer = Installer::new(options.folder.clone());
        options.programs = Arc::new(Fake(installer, build));
    };
    let Some(bench) = bench_with(&[("/", "<title>Here</title>")], fake).await else {
        return;
    };
    let browse = OpenRequest {
        mode: BrowserMode::Browse,
        ..request(Some(bench.url("/")))
    };
    let opened = bench.open_with("a", browse).await.unwrap();
    let note = &opened.notes[0];
    assert!(
        note.starts_with("Camoufox could not be started ("),
        "{note}"
    );
    assert!(note.ends_with("), so this browser is Chrome."), "{note}");
    assert!(bench.look("a").await.contains("Title: Here"));
    let events = bench.events.lock().unwrap().clone();
    let installing = events.iter().find_map(|event| {
        let event = serde_json::to_value(event).unwrap();
        (event["state"]["status"] == "installing").then(|| event["state"]["install"].clone())
    });
    assert_eq!(installing.expect("the download shows")["name"], "Camoufox");
    bench.dispose().await;
}
