use std::sync::Arc;

use fl_base::Abort;
use fl_config::{HarnessConfig, default_config};
use fl_images::{
    ContextOptions, ImageContext, ImageErrorKind, ImageInput, frame_size, list_image_models,
    network_problem, resolve_image_service, white_mask,
};
use fl_proto::image_generation::{ImageProtocol as P, ImageServiceConfig, ImagesConfig};
use serde_json::json;

use crate::server::{Server, json as ok};

#[test]
fn frames_are_multiples_of_16_within_the_limits() {
    assert_eq!(frame_size(Some("1:1"), Some("1K"), None), (1024, 1024));
    assert_eq!(frame_size(Some("1:1"), Some("4K"), None), (2880, 2880));
    assert_eq!(frame_size(Some("16:9"), Some("4K"), None), (3840, 2160));
    assert_eq!(frame_size(None, None, Some("2K")), (2048, 2048));
}

#[test]
fn a_mask_turns_transparent_white_and_opaque_black() {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_fn(2, 1, |x, _| {
        image::Rgba([1, 2, 3, if x == 0 { 0 } else { 255 }])
    })
    .write_to(&mut bytes, image::ImageFormat::Png)
    .expect("a png");
    let mask = ImageInput {
        bytes: bytes.into_inner().into(),
        media_type: "image/png".to_owned(),
        name: "m.png".to_owned(),
    };
    let painted = white_mask(&mask).expect("a mask");
    let pixels = image::load_from_memory(&painted.bytes)
        .expect("a png")
        .into_rgb8();
    assert_eq!(pixels.into_raw(), [255, 255, 255, 0, 0, 0]);
    let jpeg = ImageInput {
        media_type: "image/jpeg".to_owned(),
        ..mask
    };
    let error = white_mask(&jpeg).expect_err("not a png");
    assert_eq!(ImageErrorKind::of(&error), Some(ImageErrorKind::Invalid));
}

fn config(entry: ImageServiceConfig) -> HarnessConfig {
    let mut config = default_config();
    let mut images = ImagesConfig::default();
    images.services.insert("openai".to_owned(), entry);
    config.images = Some(images);
    config
}

#[test]
fn a_shared_provider_key_stays_on_the_provider_host() {
    let entry = ImageServiceConfig {
        provider: Some("openai".to_owned()),
        base_url: Some("https://elsewhere.example/v1".to_owned()),
        ..ImageServiceConfig::default()
    };
    let config = config(entry);
    let service = resolve_image_service(&config, "openai", &|_, _| Ok(Some("shared".to_owned())))
        .expect("a service");
    assert_eq!(
        service.base_url,
        config.providers["openai"].base_url.trim_end_matches('/')
    );
    assert_eq!(service.api_key.as_deref(), Some("shared"));
}

#[test]
fn a_missing_key_or_address_is_said() {
    let entry = ImageServiceConfig {
        base_url: Some("https://my.example/v1".to_owned()),
        ..ImageServiceConfig::default()
    };
    let error = resolve_image_service(&config(entry), "openai", &|_, _| Ok(None)).expect_err("key");
    assert_eq!(error.message, "OpenAI needs an API key in Settings");
    let error =
        resolve_image_service(&default_config(), "azure", &|_, _| Ok(None)).expect_err("address");
    assert_eq!(error.message, "Azure OpenAI needs an address in Settings");
}

#[test]
fn only_web_addresses_pass_the_network_check() {
    assert_eq!(network_problem("https://example.com", None), None);
    assert_eq!(
        network_problem("ftp://example.com", None).as_deref(),
        Some("unsupported address ftp:")
    );
    assert_eq!(
        network_problem("nonsense", None).as_deref(),
        Some("the address is not a valid URL")
    );
}

#[tokio::test]
async fn model_lists_are_read_in_the_shape_of_each_service() {
    let server = Server::new(|seen, _| match seen.path.as_str() {
        "/models" => ok(json!({ "data": [
            { "id": "a", "name": "", "architecture": { "output_modalities": ["image"] } },
            { "id": "b", "architecture": { "output_modalities": ["text"] } } ] })),
        "/object_info/CheckpointLoaderSimple" => ok(json!({ "CheckpointLoaderSimple": { "input": { "required": { "ckpt_name": [["m.ckpt"], {}] } } } })),
        _ => ok(json!({ "models": [{ "name": "models/g", "displayName": "G", "supportedGenerationMethods": ["generateContent"] }] })),
    })
    .await;
    let context = ImageContext::new(ContextOptions {
        signal: Abort::new(),
        proxy: None,
        network_problem: Arc::new(|_| None),
        report: Arc::new(|_| {}),
    });
    for (protocol, id, expected) in [
        (P::OpenaiChat, "router", "a"),
        (P::Gemini, "google", "g"),
        (P::Comfyui, "comfyui", "m.ckpt"),
    ] {
        let service = server.service(protocol, id, id);
        let listed = list_image_models(&service, &context).await.expect("a list");
        assert!(listed.checked);
        assert_eq!(listed.models.len(), 1);
        assert_eq!(listed.models[0].id, expected);
    }
    let fal = server.service(P::Fal, "fal", "fal");
    assert!(
        !list_image_models(&fal, &context)
            .await
            .expect("no list")
            .checked
    );
}
