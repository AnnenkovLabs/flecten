use std::time::Duration;

use axum::response::IntoResponse;
use fl_base::Abort;
use fl_images::{ImageErrorKind, ImageInput, ImageRequest, generate_images};
use fl_proto::image_generation::ImageProtocol as P;
use serde_json::json;

use crate::server::{PNG, Server, Steps, events, json as ok, options, png, request, run, status};

fn input() -> ImageInput {
    ImageInput {
        bytes: png().into(),
        media_type: "image/png".to_owned(),
        name: "in.png".to_owned(),
    }
}

#[tokio::test]
async fn black_forest_labs_polls_past_a_busy_status_and_keeps_its_key_at_home() {
    let server = Server::new(|seen, before| {
        let here = format!("http://{}", seen.header("host").unwrap_or_default());
        match (seen.path.as_str(), before) {
            ("/flux-3-image", _) => {
                ok(json!({ "id": "j", "polling_url": format!("{here}/status") }))
            }
            // Three answers of 429 in a row are one failed poll each.
            ("/status", 1..=3) => status(429, json!({ "message": "busy" })),
            ("/status", 4) => ok(json!({ "status": "Generating", "progress": 65 })),
            ("/status", _) => ok(
                json!({ "status": "Ready", "result": { "sample": format!("{here}/picture.png") } }),
            ),
            _ => status(404, json!({})),
        }
    })
    .await;
    let mut service = server.service(P::BlackForestLabs, "black-forest-labs", "BFL");
    service.timeout = Duration::from_secs(30);
    let steps = Steps::default();
    let generation = ImageRequest {
        model: "flux-3-image".to_owned(),
        aspect_ratio: Some("3:2".to_owned()),
        resolution: Some("2K".to_owned()),
        ..request()
    };
    let outcome = generate_images(&generation, &service, options(Abort::new(), steps.clone()))
        .await
        .expect("a picture");
    assert_eq!(outcome.images.len(), 1);
    assert_eq!(
        steps
            .lock()
            .expect("steps")
            .last()
            .and_then(|step| step.progress),
        Some(0.65)
    );
    let seen = server.seen();
    assert_eq!(
        seen[0].json(),
        json!({"prompt": generation.prompt, "aspect_ratio": "3:2", "resolution": "2k"})
    );
    assert_eq!(seen[1].header("x-key"), Some("test-key"));
    assert_eq!(seen.last().and_then(|s| s.header("x-key")), None);
}

#[tokio::test]
async fn fal_cancels_its_job_and_keeps_pictures_that_downloaded() {
    let server = Server::new(|seen, _| {
        let here = format!("http://{}", seen.header("host").unwrap_or_default());
        match seen.path.as_str() {
            "/ok" | "/slow" => ok(json!({
                "request_id": "j",
                "status_url": format!("{here}{}-status", seen.path),
                "response_url": format!("{here}/result"),
                "cancel_url": format!("{here}/cancel"),
            })),
            "/ok-status" => ok(json!({ "status": "COMPLETED" })),
            "/slow-status" => ok(json!({ "status": "IN_PROGRESS" })),
            "/result" => ok(json!({ "images": [{ "url": format!("{here}/picture.png") }, { "url": format!("{here}/gone") }] })),
            "/cancel" => ok(json!({})),
            _ => status(404, json!({})),
        }
    })
    .await;
    let service = server.service(P::Fal, "fal", "fal");
    let generation = ImageRequest {
        model: "ok".to_owned(),
        ..request()
    };
    let outcome = run(&generation, &service).await.expect("one picture");
    assert_eq!(outcome.images.len(), 1);
    assert_eq!(
        outcome.notes,
        ["One picture failed: the finished picture could not be downloaded (404)"]
    );

    let signal = Abort::new();
    let generation = ImageRequest {
        model: "slow".to_owned(),
        ..request()
    };
    let stop = signal.clone();
    let after = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        stop.cancel();
    };
    let (result, ()) = tokio::join!(
        generate_images(&generation, &service, options(signal, Steps::default())),
        after
    );
    assert!(result.expect_err("canceled").is_cancelled());
    tokio::time::sleep(Duration::from_millis(200)).await;
    let cancel = server
        .seen()
        .into_iter()
        .find(|s| s.path == "/cancel")
        .expect("a cancel call");
    assert_eq!(
        (cancel.method.as_str(), cancel.header("authorization")),
        ("PUT", Some("Key test-key"))
    );
}

#[tokio::test]
async fn a_service_that_stops_moving_times_out() {
    let server = Server::new(|seen, _| {
        let here = format!("http://{}", seen.header("host").unwrap_or_default());
        ok(json!({ "id": "j", "polling_url": format!("{here}/status"), "status": "Pending" }))
    })
    .await;
    let mut service = server.service(P::BlackForestLabs, "black-forest-labs", "BFL");
    service.timeout = Duration::from_millis(1_000);
    let error = run(&request(), &service).await.expect_err("stalled");
    assert_eq!(ImageErrorKind::of(&error), Some(ImageErrorKind::Timeout));
    assert_eq!(error.message, "BFL made no progress for 1 seconds");
}

#[tokio::test]
async fn replicate_follows_the_model_schema() {
    let server = Server::new(|seen, _| {
        let here = format!("http://{}", seen.header("host").unwrap_or_default());
        match seen.path.as_str() {
            "/models/owner/model" => ok(json!({ "latest_version": { "openapi_schema": { "components": { "schemas": { "Input": { "properties": {
                "image_input": { "type": "array" }, "num_outputs": { "type": "integer" }, "width": {}, "height": {},
            } } } } } } })),
            "/models/owner/model/predictions" => ok(json!({ "id": "p", "status": "starting", "urls": { "get": format!("{here}/get"), "cancel": format!("{here}/cancel") } })),
            "/get" => ok(json!({ "status": "succeeded", "output": [format!("{here}/picture.png"), format!("{here}/picture.png")] })),
            _ => status(404, json!({})),
        }
    })
    .await;
    let generation = ImageRequest {
        model: "owner/model".to_owned(),
        count: 2,
        images: vec![input()],
        quality: Some("high".to_owned()),
        resolution: Some("1K".to_owned()),
        ..request()
    };
    let outcome = run(
        &generation,
        &server.service(P::Replicate, "replicate", "Replicate"),
    )
    .await
    .expect("pictures");
    assert_eq!(outcome.images.len(), 2);
    assert_eq!(outcome.notes, ["Replicate ignored quality."]);
    let body = server.seen()[1].json();
    assert_eq!(body["input"]["num_outputs"], 2);
    assert_eq!(body["input"]["width"], 1024);
    assert_eq!(
        body["input"]["image_input"][0],
        format!("data:image/png;base64,{PNG}")
    );
}

#[tokio::test]
async fn replicate_cancels_with_an_empty_request() {
    let server = Server::new(|seen, _| {
        let here = format!("http://{}", seen.header("host").unwrap_or_default());
        match seen.path.as_str() {
            "/models/owner/model" => ok(json!({})),
            "/cancel" => ok(json!({})),
            _ => ok(json!({ "id": "p", "status": "starting", "urls": { "get": format!("{here}/get"), "cancel": format!("{here}/cancel") } })),
        }
    })
    .await;
    let service = server.service(P::Replicate, "replicate", "Replicate");
    let generation = ImageRequest {
        model: "owner/model".to_owned(),
        ..request()
    };
    let signal = Abort::new();
    let stop = signal.clone();
    let after = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        stop.cancel();
    };
    let (result, ()) = tokio::join!(
        generate_images(&generation, &service, options(signal, Steps::default())),
        after
    );
    assert!(result.expect_err("canceled").is_cancelled());
    tokio::time::sleep(Duration::from_millis(200)).await;
    let cancel = server
        .seen()
        .into_iter()
        .find(|s| s.path == "/cancel")
        .expect("a cancel call");
    assert_eq!(
        (cancel.method.as_str(), cancel.header("content-type")),
        ("POST", None)
    );
}

#[tokio::test]
async fn refusals_are_moderation() {
    let server = Server::new(|seen, _| match seen.path.as_str() {
        "/image/generate/default" => {
            let here = format!("http://{}", seen.header("host").unwrap_or_default());
            ok(json!({ "data": [{ "is_image_safe": false }, { "is_image_safe": true, "url": format!("{here}/picture.png") }] }))
        }
        "/stable-image/generate/core" => ok(json!({ "finish_reason": "CONTENT_FILTERED" })),
        "/images/generations" => status(400, json!({ "error": { "code": "moderation_blocked", "message": "Prompt refused" } })),
        "/models/default:generateContent" => ok(json!({ "candidates": [{ "finishReason": "IMAGE_SAFETY" }] })),
        _ => status(404, json!({})),
    })
    .await;
    let drawn = run(
        &request(),
        &server.service(P::Ideogram, "ideogram", "Ideogram"),
    )
    .await
    .expect("a picture");
    assert_eq!(drawn.notes, ["One picture was refused by Ideogram."]);
    let core = ImageRequest {
        model: "core".to_owned(),
        ..request()
    };
    for (generation, service, message) in [
        (
            core,
            server.service(P::Stability, "stability", "Stability AI"),
            "Stability AI: CONTENT_FILTERED",
        ),
        (
            request(),
            server.service(P::OpenaiImages, "recraft", "Recraft"),
            "Recraft answered 400: Prompt refused",
        ),
        (
            request(),
            server.service(P::Gemini, "google", "Gemini"),
            "Gemini refused the request (IMAGE_SAFETY)",
        ),
    ] {
        let error = run(&generation, &service).await.expect_err("refused");
        assert_eq!(
            (ImageErrorKind::of(&error), error.message.as_str()),
            (Some(ImageErrorKind::Moderation), message)
        );
    }
}

#[tokio::test]
async fn openai_images_streams_a_draft_and_edits_in_multipart() {
    let server = Server::new(|seen, _| match seen.path.as_str() {
        "/images/generations" => events(&[
            json!({ "type": "image_generation.partial_image", "b64_json": PNG }),
            json!({ "type": "image_generation.completed", "b64_json": PNG, "revised_prompt": "A hill" }),
        ]),
        "/images/edits" => ok(json!({ "data": [{ "b64_json": PNG }] })),
        _ => status(404, json!({})),
    })
    .await;
    let service = server.service(P::OpenaiImages, "openai", "OpenAI");
    let steps = Steps::default();
    let outcome = generate_images(&request(), &service, options(Abort::new(), steps.clone()))
        .await
        .expect("a picture");
    assert_eq!(outcome.images[0].revised_prompt.as_deref(), Some("A hill"));
    assert_eq!(
        steps.lock().expect("steps")[0].preview.as_deref(),
        Some(&png()[..])
    );
    let body = server.seen()[0].json();
    assert_eq!(
        (&body["stream"], &body["partial_images"]),
        (&json!(true), &json!(2))
    );

    let edit = ImageRequest {
        images: vec![input()],
        mask: Some(input()),
        ..request()
    };
    run(&edit, &service).await.expect("an edit");
    let sent = server.seen().pop().expect("a request");
    assert!(
        sent.header("content-type")
            .is_some_and(|t| t.starts_with("multipart/form-data"))
    );
    let form = String::from_utf8_lossy(&sent.body).into_owned();
    for part in [
        r#"name="model""#,
        r#"name="image"; filename="in.png""#,
        r#"name="mask"; filename="in.png""#,
    ] {
        assert!(form.contains(part), "{part}");
    }
}

#[tokio::test]
async fn one_failed_request_of_two_is_a_note_and_links_get_no_key() {
    let server = Server::new(|seen, before| match before {
        0 => {
            let here = format!("http://{}", seen.header("host").unwrap_or_default());
            ok(json!({ "data": [{ "url": format!("{here}/picture.png") }] }))
        }
        _ => status(500, json!({ "error": { "message": "Generation failed" } })),
    })
    .await;
    let mut service = server.service(P::OpenaiImages, "seedream", "Seedream");
    service
        .headers
        .insert("Authorization".to_owned(), "Bearer custom".to_owned());
    let outcome = run(
        &ImageRequest {
            count: 2,
            ..request()
        },
        &service,
    )
    .await
    .expect("one picture");
    assert_eq!(
        outcome.notes,
        ["One picture failed: Seedream answered 500: Generation failed"]
    );
    let seen = server.seen();
    assert_eq!(seen[0].header("authorization"), Some("Bearer custom"));
    let link = seen
        .iter()
        .find(|s| s.path == "/picture.png")
        .expect("the download");
    assert_eq!(link.header("authorization"), None);
}

#[tokio::test]
async fn responses_chat_and_dashscope_return_pictures() {
    let server = Server::new(|seen, _| {
        let data = format!("data:image/png;base64,{PNG}");
        match seen.path.as_str() {
            "/responses" => events(&[json!({ "type": "response.output_item.done", "item": {
                "type": "image_generation_call", "status": "completed", "result": PNG, "revised_prompt": "Sunny" } })]),
            "/chat/completions" => ok(json!({ "choices": [{ "message": { "images": [{ "image_url": { "url": data } }] } }] })),
            "/api/v1/services/aigc/multimodal-generation/generation" => {
                ok(json!({ "output": { "choices": [{ "message": { "content": [{ "text": "x" }, { "image": data }] } }] } }))
            }
            _ => status(404, json!({})),
        }
    })
    .await;
    let mut responses = server.service(P::OpenaiResponses, "openai", "OpenAI");
    responses.chat_model = Some("chat-model".to_owned());
    for service in [
        responses,
        server.service(P::OpenaiChat, "router", "Router"),
        server.service(P::Dashscope, "dashscope", "DashScope"),
    ] {
        let outcome = run(&request(), &service).await.expect("a picture");
        assert_eq!(outcome.images[0].media_type, "image/png");
    }
    assert_eq!(server.seen()[0].json()["model"], "chat-model");
}

#[tokio::test]
async fn comfyui_runs_the_plain_graph_without_a_socket() {
    let server = Server::new(|seen, _| match seen.path.as_str() {
        "/prompt" => ok(json!({ "prompt_id": "c" })),
        "/history/c" => ok(json!({ "c": { "outputs": {
            "preview": { "images": [{ "filename": "skip.png", "subfolder": "", "type": "temp" }] },
            "final": { "images": [{ "filename": "out.png", "subfolder": "g", "type": "output" }] } } } })),
        "/view?filename=out.png&subfolder=g&type=output" => png().into_response(),
        _ => status(404, json!({})),
    })
    .await;
    let outcome = run(
        &request(),
        &server.service(P::Comfyui, "comfyui", "ComfyUI"),
    )
    .await
    .expect("a picture");
    assert_eq!(outcome.images.len(), 1);
    let prompt = server
        .seen()
        .into_iter()
        .find(|s| s.path == "/prompt")
        .expect("the job")
        .json();
    assert_eq!(prompt["prompt"]["1"]["inputs"]["ckpt_name"], "default");
}

#[tokio::test]
async fn automatic1111_returns_at_most_the_asked_count() {
    let server = Server::new(|seen, _| match seen.path.as_str() {
        "/sdapi/v1/txt2img" => ok(json!({ "images": [PNG, PNG] })),
        _ => status(404, json!({})),
    })
    .await;
    let outcome = run(
        &request(),
        &server.service(P::Automatic1111, "automatic1111", "A1111"),
    )
    .await
    .expect("a picture");
    assert_eq!(outcome.images.len(), 1);
    assert_eq!(
        server.seen()[0].header("authorization"),
        Some("Basic dGVzdC1rZXk=")
    );
}
