//! What a person sees while a picture is drawn, and answers with more than the picture.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use fl_base::Abort;
use fl_images::{ImageErrorKind, ImageInput, ImageRequest, generate_images};
use fl_proto::image_generation::ImageProtocol as P;
use serde_json::json;

use crate::server::{PNG, Server, Steps, json as ok, options, png, request, run, status};

#[tokio::test]
async fn an_edit_of_xai_carries_the_picture_in_json() {
    let server = Server::new(|_, _| ok(json!({ "data": [{ "b64_json": PNG }] }))).await;
    let input = ImageInput {
        bytes: png().into(),
        media_type: "image/png".to_owned(),
        name: "in.png".to_owned(),
    };
    let edit = ImageRequest {
        resolution: Some("1K".to_owned()),
        images: vec![input],
        ..request()
    };
    run(&edit, &server.service(P::OpenaiImages, "xai", "xAI"))
        .await
        .expect("an edit");
    let sent = &server.seen()[0];
    assert_eq!(sent.path, "/images/edits");
    let body = sent.json();
    assert_eq!(
        body["image"],
        json!({ "url": format!("data:image/png;base64,{PNG}"), "type": "image_url" })
    );
    assert_eq!(body["resolution"], "1k");
}

#[tokio::test]
async fn gemini_gives_its_last_picture_and_not_a_thought() {
    let server = Server::new(|_, _| {
        let part = |data: &str| json!({ "inlineData": { "mimeType": "image/png", "data": data } });
        let mut thought = part("dGhvdWdodA==");
        thought["thought"] = json!(true);
        ok(json!({ "candidates": [{ "content": { "parts": [part("ZWFybGllcg=="), part(PNG), thought] } }] }))
    })
    .await;
    let drawn = run(&request(), &server.service(P::Gemini, "google", "Gemini"))
        .await
        .expect("a picture");
    assert_eq!(drawn.images.len(), 1);
    assert_eq!(drawn.images[0].bytes, png());
    assert_eq!(server.seen()[0].header("x-goog-api-key"), Some("test-key"));
}

#[tokio::test]
async fn a_moderated_picture_tells_every_reason() {
    let server = Server::new(|seen, _| match seen.path.as_str() {
        "/default" => ok(json!({ "id": "j", "polling_url": format!("http://{}/status", seen.header("host").unwrap_or_default()) })),
        _ => ok(json!({ "status": "Content Moderated", "details": { "Moderation Reasons": ["reason one", "reason two"] } })),
    })
    .await;
    let error = run(
        &request(),
        &server.service(P::BlackForestLabs, "black-forest-labs", "BFL"),
    )
    .await
    .expect_err("refused");
    assert_eq!(ImageErrorKind::of(&error), Some(ImageErrorKind::Moderation));
    assert_eq!(error.message, "BFL: reason one, reason two");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn automatic1111_shows_the_picture_as_it_grows() {
    let looks = Arc::new(AtomicUsize::new(0));
    let server = Server::new(move |seen, _| match seen.path.split('?').next() {
        Some("/sdapi/v1/txt2img") => {
            // A second look at the progress means that the answer to the first one was taken.
            let started = Instant::now();
            while looks.load(Ordering::SeqCst) < 2 && started.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(20));
            }
            ok(json!({ "images": [PNG] }))
        }
        Some("/sdapi/v1/progress") => {
            looks.fetch_add(1, Ordering::SeqCst);
            ok(json!({ "progress": 0.5, "current_image": PNG }))
        }
        _ => status(404, json!({})),
    })
    .await;
    let steps = Steps::default();
    let service = server.service(P::Automatic1111, "automatic1111", "A1111");
    generate_images(&request(), &service, options(Abort::new(), steps.clone()))
        .await
        .expect("a picture");
    let steps = steps.lock().expect("steps");
    let shown = steps
        .iter()
        .find(|step| step.preview.is_some())
        .expect("a preview");
    assert_eq!(
        (shown.progress, shown.preview.as_deref()),
        (Some(0.5), Some(&png()[..]))
    );
}

#[tokio::test]
async fn a_slow_picture_has_time_while_it_moves() {
    let server = Server::new(|seen, before| {
        let here = format!("http://{}", seen.header("host").unwrap_or_default());
        match seen.path.as_str() {
            "/default" => ok(json!({ "id": "j", "polling_url": format!("{here}/status") })),
            "/status" if before < 4 => {
                ok(json!({ "status": "Generating", "progress": before * 20 }))
            }
            _ => ok(
                json!({ "status": "Ready", "result": { "sample": format!("{here}/picture.png") } }),
            ),
        }
    })
    .await;
    let mut service = server.service(P::BlackForestLabs, "black-forest-labs", "Slow");
    service.timeout = Duration::from_millis(1_500);
    let started = Instant::now();
    let drawn = run(&request(), &service).await.expect("a picture");
    assert_eq!(drawn.images.len(), 1);
    assert!(
        started.elapsed() > service.timeout,
        "{:?}",
        started.elapsed()
    );
}
