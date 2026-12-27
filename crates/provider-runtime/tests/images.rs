use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_config::Protocol;
use fl_events::media::image_dimensions;
use fl_events::{ImagePart, Message, UserMessage};
use fl_provider_runtime::{
    RgbaImage, VisionSizingProfile, downscale_rgba, encode_png, jpeg_exif_orientation,
    scale_image_part, scale_request_images, target_image_size, vision_sizing_profile,
};
use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageEncoder, Rgba};

use crate::support::request;

fn part(media_type: &str, bytes: &[u8]) -> ImagePart {
    ImagePart {
        media_type: media_type.to_owned(),
        data: STANDARD.encode(bytes).into(),
        inline: None,
        path: None,
        name: None,
        at_seconds: None,
        estimated_tokens: None,
    }
}

fn png(width: u32, height: u32) -> Vec<u8> {
    encode_png(&RgbaImage::from_pixel(
        width,
        height,
        Rgba([40, 120, 200, 255]),
    ))
}

fn jpeg(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let pixels = vec![90; (width * height * 3) as usize];
    JpegEncoder::new(&mut out)
        .write_image(&pixels, width, height, ExtendedColorType::Rgb8)
        .unwrap();
    out
}

fn size_of(part: &ImagePart) -> (u32, u32) {
    let bytes = STANDARD.decode(part.data.as_bytes()).unwrap();
    image_dimensions(&bytes, &part.media_type).unwrap()
}

#[test]
fn every_provider_gets_its_own_size() {
    let sized = |width, height, protocol, model: &str| {
        let target = target_image_size(width, height, protocol, model);
        (target.width, target.height, target.estimated_tokens)
    };
    let chat = Protocol::OpenaiChat;
    assert_eq!(sized(540, 540, chat, "gpt-4o"), (512, 512, 255));
    assert_eq!(sized(1280, 720, chat, "gpt-4o"), (1024, 576, 765));
    assert_eq!(sized(1920, 1080, chat, "gpt-4o").0, 1365);
    let patch = sized(1920, 1080, Protocol::OpenaiResponses, "gpt-5.2");
    assert_eq!((patch.0, patch.1), (1536, 864));
    assert_eq!(sized(2000, 2000, chat, "gpt-4.1-mini").0, 1248);
    let claude = Protocol::AnthropicMessages;
    assert_eq!(sized(2000, 2000, claude, "claude-sonnet-4-6").0, 1092);
    let wide = sized(1920, 1080, claude, "claude-sonnet-4-6");
    assert_eq!((wide.0, wide.1), (1456, 812));
    assert_eq!(sized(1920, 1080, Protocol::Gemini, "g"), (1365, 768, 516));
    assert_eq!(sized(900, 600, Protocol::Gemini, "g"), (768, 512, 258));
    assert_eq!(sized(120, 80, chat, "gpt-4o").0, 120);
    assert_eq!(
        vision_sizing_profile(chat, "openai/gpt-4.1-mini"),
        VisionSizingProfile::OpenaiPatch
    );
}

#[test]
fn pictures_are_shrunk_turned_and_named_by_their_bytes() {
    let scale = |part: &ImagePart| scale_image_part(part, Protocol::OpenaiChat, "gpt-4o", None);
    let shot = part("image/png", &png(540, 540));
    let small = scale(&shot);
    assert_eq!(
        (size_of(&small), small.estimated_tokens),
        ((512, 512), Some(255))
    );
    assert_eq!(scale(&shot).data, small.data);

    let plain = jpeg(400, 200);
    // An Exif segment that says "turn a quarter to the right", right after the start marker.
    let mut tiff =
        b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
    let mut turned = plain[..2].to_vec();
    turned.extend([0xff, 0xe1]);
    turned.extend((tiff.len() as u16 + 2).to_be_bytes());
    turned.append(&mut tiff);
    turned.extend(&plain[2..]);
    assert_eq!(jpeg_exif_orientation(&turned), 6);
    assert_eq!(size_of(&scale(&part("image/jpeg", &turned))), (200, 400));

    let mislabeled = scale(&part("image/png", &jpeg(120, 120)));
    assert_eq!(mislabeled.media_type, "image/jpeg");
    let gif = part("image/gif", b"GIF89a");
    assert_eq!(scale(&gif), gif);
    let broken = part("image/png", &png(10, 10)[..12]);
    assert_eq!(scale(&broken), broken);

    let mut stripes = RgbaImage::from_pixel(2, 2, Rgba([0, 0, 0, 255]));
    stripes.put_pixel(1, 0, Rgba([200, 200, 200, 255]));
    stripes.put_pixel(1, 1, Rgba([200, 200, 200, 255]));
    let mean = downscale_rgba(&stripes, 1, 1).get_pixel(0, 0).0;
    assert_eq!(mean, [100, 100, 100, 255]);
}

#[test]
fn deep_and_heavy_pictures_fit_too() {
    use image::{ImageBuffer, ImageFormat, Rgb, RgbImage};
    let file = |write: &dyn Fn(&mut std::io::Cursor<Vec<u8>>)| {
        let mut out = std::io::Cursor::new(Vec::new());
        write(&mut out);
        out.into_inner()
    };
    // Screenshots with a wide range of colours have 16 bits per channel.
    let deep = ImageBuffer::from_pixel(540, 540, Rgb([25_600_u16, 38_400, 51_200]));
    let deep = file(&|out| deep.write_to(out, ImageFormat::Png).unwrap());
    let small = scale_image_part(
        &part("image/png", &deep),
        Protocol::OpenaiChat,
        "gpt-4o",
        None,
    );
    assert_eq!(size_of(&small), (512, 512));

    let mut seed = 1_234_567_u32;
    let noise = RgbImage::from_fn(300, 300, |_, _| {
        Rgb([0; 3].map(|_: u8| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff;
            (seed >> 16) as u8
        }))
    });
    let noisy = file(&|out| noise.write_to(out, ImageFormat::Png).unwrap());
    let claude = Protocol::AnthropicMessages;
    let light = scale_image_part(
        &part("image/png", &noisy),
        claude,
        "claude-sonnet-4-6",
        Some(15_000),
    );
    assert_eq!(light.media_type, "image/jpeg");
    assert!(STANDARD.decode(light.data.as_bytes()).unwrap().len() <= 15_000);

    let tall = target_image_size(1280, 10_000, claude, "claude-sonnet-4-6");
    assert!(
        tall.height <= 1568 && tall.width >= 1,
        "{}x{}",
        tall.width,
        tall.height
    );
}

#[tokio::test]
async fn a_provider_gets_the_small_picture_and_the_chat_keeps_its_own() {
    use crate::support::{chat_answer, collect, config, serve};
    let (url, log) = serve(std::sync::Arc::new(|_| chat_answer())).await;
    let config = config(
        "sized",
        "gpt-4o",
        serde_json::json!({"sized": {"protocol": "openai-chat", "baseUrl": url, "apiKey": "k",
            "models": {"gpt-4o": {"vision": true}}}}),
    );
    let active = crate::registry::registry()
        .create_provider(&config, None)
        .unwrap();
    let shot = part("image/png", &png(540, 540));
    let mut ask = request("gpt-4o");
    ask.messages = vec![
        UserMessage {
            content: "check".to_owned(),
            images: Some(vec![shot.clone()]),
            ..UserMessage::default()
        }
        .into(),
    ]
    .into();
    collect(&active.provider, ask.clone()).await.unwrap();
    assert_eq!(ask.messages[0].as_user().unwrap().images, Some(vec![shot]));
    let body = log.lock().unwrap()[0].json();
    let sent = body["messages"][1]["content"].as_array().unwrap();
    let picture = sent.iter().find(|one| one["type"] == "image_url").unwrap();
    let address = picture["image_url"]["url"].as_str().unwrap();
    let data = address.strip_prefix("data:image/png;base64,").unwrap();
    let bytes = STANDARD.decode(data).unwrap();
    assert_eq!(image_dimensions(&bytes, "image/png"), Some((512, 512)));
}

#[test]
fn old_and_unsendable_pictures_become_notes() {
    let with = |content: &str, images: Vec<ImagePart>| -> Message {
        UserMessage {
            content: content.to_owned(),
            images: Some(images),
            ..UserMessage::default()
        }
        .into()
    };
    let mut avif = part("image/avif", b"????ftypavif");
    avif.name = Some("a.avif".to_owned());
    let mut ask = request("claude-x");
    ask.messages = vec![with("first", vec![avif.clone()]), with("second", vec![])].into();
    let fitted = scale_request_images(ask.clone(), Protocol::AnthropicMessages, 16).unwrap();
    let first = fitted.messages[0].as_user().unwrap();
    assert_eq!(
        first.content,
        "first\n\n[Earlier image \"a.avif\" omitted: Anthropic does not accept AVIF images]"
    );
    assert_eq!(first.images, None);

    ask.messages = vec![with("now", vec![avif])].into();
    let error = scale_request_images(ask.clone(), Protocol::AnthropicMessages, 16);
    assert!(
        error
            .unwrap_err()
            .message
            .starts_with("Anthropic does not accept AVIF")
    );

    let mut shot = part("image/png", &png(20, 20));
    shot.path = Some("/s.png".to_owned());
    ask.messages = vec![with("two", vec![shot.clone(), shot])].into();
    let fitted = scale_request_images(ask, Protocol::OpenaiChat, 1).unwrap();
    let message = fitted.messages[0].as_user().unwrap();
    assert!(message.content.ends_with(
        "[Earlier image \"image\" omitted to stay within provider image limit (use read on \"/s.png\" to inspect again)]"
    ));
    assert_eq!(message.images.as_ref().unwrap().len(), 1);
}
