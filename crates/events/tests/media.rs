use std::fs;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::testing::temp_dir;
use fl_events::ImagePart;
use fl_events::image::{image_media_type, read_image};
use fl_events::media::{estimate_media, image_dimensions, media_tokens};

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    bytes.extend(width.to_be_bytes());
    bytes.extend(height.to_be_bytes());
    bytes
}

fn jpeg(before_frame: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 1];
    bytes.extend(before_frame);
    bytes.extend([0xff, 0xc2, 0, 11, 8, 4, 0, 8, 0, 1, 0, 0, 0]);
    bytes
}

#[test]
fn magic_bytes_name_the_format() {
    assert_eq!(image_media_type(&png(1, 1)), Some("image/png"));
    assert_eq!(image_media_type(&jpeg(&[])), Some("image/jpeg"));
    assert_eq!(image_media_type(b"GIF89a"), Some("image/gif"));
    assert_eq!(
        image_media_type(b"RIFF\0\0\0\0WEBPVP8 "),
        Some("image/webp")
    );
    assert_eq!(image_media_type(b"\0\0\0\x20ftypavif"), Some("image/avif"));
    assert_eq!(image_media_type(b"\0\0\0\x20ftypheic"), None);
    assert_eq!(image_media_type(b""), None);
}

#[test]
fn headers_tell_the_size() {
    assert_eq!(
        image_dimensions(&png(2048, 1024), "image/png"),
        Some((2048, 1024))
    );
    assert_eq!(
        image_dimensions(b"GIF89a\x40\x01\xf0\0", "image/gif"),
        Some((320, 240))
    );
    assert_eq!(
        image_dimensions(&jpeg(&[]), "image/jpeg"),
        Some((2048, 1024))
    );
    assert_eq!(
        image_dimensions(&jpeg(&[0xff, 0xff]), "image/jpeg"),
        Some((2048, 1024))
    );
    assert_eq!(image_dimensions(&jpeg(&[0xff, 0xd9]), "image/jpeg"), None);
    assert_eq!(image_dimensions(&jpeg(&[])[..14], "image/jpeg"), None);
    assert_eq!(image_dimensions(&png(1, 1)[..20], "image/png"), None);
}

#[test]
fn files_reserve_room_in_the_context() {
    assert_eq!(estimate_media(&png(2048, 1024), "image/png"), 1445);
    assert_eq!(estimate_media(&png(8192, 4096), "image/png"), 1445);
    assert_eq!(estimate_media(b"?", "image/webp"), 2048);
    assert_eq!(estimate_media(b"%PDF-1.7", "application/pdf"), 4096);
    assert_eq!(estimate_media(&[0; 30_001], "application/pdf"), 10_001);
    assert_eq!(estimate_media(&[0; 250_001], "audio/ogg"), 626);

    let part = |media_type: &str, length: usize| ImagePart {
        media_type: media_type.into(),
        inline: None,
        path: None,
        data: "A".repeat(length).into(),
        name: None,
        at_seconds: None,
        estimated_tokens: None,
    };
    assert_eq!(media_tokens(&part("image/png", 9)), 1024);
    assert_eq!(media_tokens(&part("application/pdf", 40_001)), 10_001);
    assert_eq!(media_tokens(&part("audio/wav", 1_024_001)), 1921);
    assert_eq!(
        media_tokens(&ImagePart {
            estimated_tokens: Some(7),
            ..part("audio/wav", 1)
        }),
        7
    );
}

#[test]
fn an_image_file_becomes_a_part() {
    let dir = temp_dir();
    let path = dir.join("shot.bin");
    fs::write(&path, png(10, 10)).unwrap();
    let part = read_image(&path).unwrap();
    assert_eq!(
        (part.media_type.as_str(), part.name.as_deref()),
        ("image/png", Some("shot.bin"))
    );
    assert_eq!(STANDARD.decode(&*part.data).unwrap(), png(10, 10));
    assert_eq!(part.estimated_tokens, Some(255));

    fs::write(&path, "text").unwrap();
    let error = |path: &std::path::Path| read_image(path).unwrap_err().to_string();
    assert_eq!(
        error(&path),
        "Unsupported image. Use PNG, JPEG, WebP, GIF or AVIF."
    );
    fs::File::create(&path)
        .unwrap()
        .set_len(10 * 1024 * 1024 + 1)
        .unwrap();
    assert_eq!(
        error(&path),
        "Images must be regular files between 1 byte and 10 MiB."
    );
    assert_eq!(
        error(&dir),
        "Images must be regular files between 1 byte and 10 MiB."
    );
}

#[test]
fn a_text_that_mentions_the_header_of_a_pdf_is_no_pdf() {
    use fl_events::media::is_pdf;
    assert!(!is_pdf(
        "notes.md",
        "# Parser\n\nCheck `%PDF-1.4` first. Привет".as_bytes()
    ));
    assert!(is_pdf("report", b"%PDF-1.7\n1 0 obj"));
    assert!(is_pdf("report.PDF", b"\n%PDF-1.7\n1 0 obj"));
    assert!(is_pdf("report", b"junk\xff%PDF-1.7"));
}
