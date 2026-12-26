//! The image tool: what the model is told, where pictures go, and what costs nothing.

use std::sync::{Arc, Mutex};

use axum::Json;
use axum::http::StatusCode;
use axum::routing::post;
use fl_base::testing::temp_dir;
use fl_config::{default_config, parse_config};
use fl_events::ToolResult;
use fl_ports::testing::tool_context;
use fl_ports::{Tool, ToolContext};
use fl_tools_session::generate_image_tool;
use serde_json::{Value, json};

const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

/// The tool with two models of a service that refuses one prompt, and how often that was asked.
async fn tool() -> (Arc<dyn Tool>, Arc<Mutex<u32>>) {
    let asked = Arc::<Mutex<u32>>::default();
    let count = Arc::clone(&asked);
    let paint = move |Json(body): Json<Value>| {
        *count.lock().unwrap() += 1;
        let blocked =
            json!({ "error": { "code": "moderation_blocked", "message": "not allowed" } });
        let drawn = json!({ "data": [{ "b64_json": PIXEL, "revised_prompt": "a calm fox" }] });
        async move {
            match body["prompt"] == "blocked" {
                true => (StatusCode::BAD_REQUEST, Json(blocked)),
                false => (StatusCode::OK, Json(drawn)),
            }
        }
    };
    let app = axum::Router::new().route("/v1/images/generations", post(paint));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    let mut config = json!(default_config());
    config["images"] = json!({
        "services": { "studio": { "name": "Studio", "protocol": "openai-images", "baseUrl": url,
            "apiKey": "studio-secret" } },
        "models": [
            { "id": "painter", "service": "studio", "model": "painter", "useWhen": "Photos and\nillustrations" },
            { "id": "poster", "service": "studio", "model": "poster", "useWhen": "Text inside the picture" },
        ],
    });
    let config = Arc::new(parse_config(config).unwrap());
    let made = generate_image_tool(
        config,
        Arc::new(|_, _| Ok(None)),
        Arc::new(|_, _, _, _, _| None),
    );
    (made.expect("the tool"), asked)
}

async fn run(tool: &Arc<dyn Tool>, args: Value, context: &ToolContext) -> ToolResult {
    let args = tool.refine(args).expect("arguments");
    tool.execute(args, context.clone())
        .await
        .expect("the tool ran")
}

#[tokio::test]
async fn pictures_go_to_free_names_and_a_copy_stays_with_the_chat() {
    let none = generate_image_tool(
        Arc::new(default_config()),
        Arc::new(|_, _| Ok(None)),
        Arc::new(|_, _, _, _, _| None),
    );
    assert!(none.is_none());
    let (tool, _) = tool().await;
    let spec = tool.spec();
    assert!(
        spec.description
            .contains("- `painter` (default): Photos and illustrations")
    );
    assert!(
        spec.description
            .contains("- `poster`: Text inside the picture")
    );
    assert_eq!(
        json!(spec.parameters)["properties"]["model"]["enum"],
        json!(["painter", "poster"])
    );

    let dir = temp_dir();
    let mut context = tool_context(&dir);
    let id = "a".repeat(64);
    let reference = json!([{ "id": id, "mediaType": "image/png", "bytes": 70 }]);
    let kept = Arc::<Mutex<usize>>::default();
    let count = Arc::clone(&kept);
    context.save_media = Some(Arc::new(move |parts| {
        *count.lock().unwrap() += parts.len();
        let reference = serde_json::from_value(reference.clone()).unwrap();
        Box::pin(async move { Ok(reference) })
    }));
    let fox = json!({ "prompt": "Лиса в снегу", "path": "art/fox.jpg" });
    let first = run(&tool, fox.clone(), &context).await;
    let second = run(&tool, fox, &context).await;
    assert!(first.output.contains("- art/fox.png (1x1)"), "{first:?}");
    assert!(
        second.output.contains("- art/fox-2.png"),
        "{}",
        second.output
    );
    assert_eq!(
        (first.attachments.unwrap().len(), *kept.lock().unwrap()),
        (1, 2)
    );
    let data = first.data.unwrap();
    assert_eq!(
        (&data["kind"], &data["model"], &data["revisedPrompt"]),
        (
            &json!("generated_images"),
            &json!("painter"),
            &json!("a calm fox")
        )
    );
    let image = &data["images"][0];
    assert_eq!(
        (&image["path"], &image["attachmentId"]),
        (&json!("art/fox.png"), &json!(id))
    );
    assert_eq!((&image["width"], &image["height"]), (&json!(1), &json!(1)));

    let named = run(
        &tool,
        json!({ "prompt": "Лиса в снегу" }),
        &tool_context(&dir),
    )
    .await;
    assert!(
        named.output.contains("generated-images/лиса-в-снегу.png"),
        "{}",
        named.output
    );
}

#[tokio::test]
async fn what_is_wrong_here_is_found_before_the_service_is_paid() {
    let (tool, asked) = tool().await;
    let dir = temp_dir();
    let project = dir.join("project");
    std::fs::create_dir(&project).unwrap();
    std::fs::write(project.join("text.png"), "not a picture").unwrap();
    let context = tool_context(&project);
    for args in [
        json!({ "prompt": "x", "images": ["none.png"] }),
        json!({ "prompt": "x", "path": "../out.png" }),
        json!({ "prompt": "x", "images": ["text.png"] }),
        json!({ "prompt": "x", "mask": "text.png" }),
    ] {
        let result = run(&tool, args.clone(), &context).await;
        assert!(!result.ok, "{args}");
        let error = result.error.unwrap();
        assert_eq!(
            error.contains("pass that picture in images"),
            args["mask"] == "text.png",
            "{error}"
        );
    }
    assert_eq!(*asked.lock().unwrap(), 0);
    assert!(!dir.join("out.png").exists());

    let refused = run(&tool, json!({ "prompt": "blocked" }), &context).await;
    assert!(
        refused
            .error
            .unwrap()
            .contains("Do not send the same prompt again")
    );
    let data = refused.data.unwrap();
    assert_eq!(
        (&data["kind"], &data["reason"]),
        (&json!("image_error"), &json!("moderation"))
    );
    assert_eq!(*asked.lock().unwrap(), 1);
}
