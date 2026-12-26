//! Decoding, shrinking and encoding of PNG and JPEG.

use std::io::Cursor;

use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::imageops::{self, FilterType as Resampling};
use image::metadata::Orientation;
use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageFormat, ImageReader,
    RgbaImage,
};

const JPEG_QUALITIES: [u8; 4] = [85, 75, 65, 55];
/// About 256 MiB of pixels; a small file that claims more is refused.
const MAX_DECODED_PIXELS: u64 = 64_000_000;

/// The EXIF orientation of a JPEG, 1 to 8; 1 when it has none.
pub fn jpeg_exif_orientation(bytes: &[u8]) -> u8 {
    JpegDecoder::new(Cursor::new(bytes))
        .ok()
        .and_then(|mut decoder| decoder.orientation().ok())
        .map_or(1, Orientation::to_exif)
}

/// The pixels of a PNG or a JPEG, turned upright. Other formats give nothing, so that animations
/// are never flattened.
pub fn decode_encoded_image(bytes: &[u8], media_type: &str) -> Option<RgbaImage> {
    let format = match media_type {
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        _ => return None,
    };
    let mut decoder = ImageReader::with_format(Cursor::new(bytes), format)
        .into_decoder()
        .ok()?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MAX_DECODED_PIXELS {
        return None;
    }
    let orientation = if format == ImageFormat::Jpeg {
        decoder.orientation().unwrap_or(Orientation::NoTransforms)
    } else {
        Orientation::NoTransforms
    };
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    Some(image.into_rgba8())
}

/// The picture at the new size.
pub fn downscale_rgba(image: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    if image.dimensions() == (width, height) {
        return image.clone();
    }
    imageops::resize(image, width, height, Resampling::Triangle)
}

fn has_alpha(image: &RgbaImage) -> bool {
    image.pixels().any(|pixel| pixel.0[3] != 255)
}

/// A PNG without the alpha channel when every pixel is opaque.
pub fn encode_png(image: &RgbaImage) -> Vec<u8> {
    let (width, height) = image.dimensions();
    let (pixels, color) = if has_alpha(image) {
        (image.as_raw().clone(), ExtendedColorType::Rgba8)
    } else {
        let opaque = image.pixels().flat_map(|p| [p.0[0], p.0[1], p.0[2]]);
        (opaque.collect(), ExtendedColorType::Rgb8)
    };
    let mut out = Vec::new();
    // The Sub filter shrinks screenshots with flat regions by 20 to 40 percent.
    let encoder =
        PngEncoder::new_with_quality(&mut out, CompressionType::Level(6), FilterType::Sub);
    // Writing to memory fails only for an empty picture, which then has no bytes.
    if encoder.write_image(&pixels, width, height, color).is_err() {
        out.clear();
    }
    out
}

/// Transparent pixels are laid on white, so that they never turn black.
fn on_white(image: &RgbaImage) -> Vec<u8> {
    let mix =
        |value: u8, alpha: f64| (f64::from(value) * alpha + 255.0 * (1.0 - alpha)).round() as u8;
    image
        .pixels()
        .flat_map(|pixel| {
            let [r, g, b, a] = pixel.0;
            let alpha = f64::from(a) / 255.0;
            [mix(r, alpha), mix(g, alpha), mix(b, alpha)]
        })
        .collect()
}

fn encode_jpeg(image: &RgbaImage, pixels: &[u8], quality: u8) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (width, height) = image.dimensions();
    JpegEncoder::new_with_quality(&mut out, quality)
        .write_image(pixels, width, height, ExtendedColorType::Rgb8)
        .ok()?;
    Some(out)
}

/// The picture at the new size within `max_bytes`: a PNG stays one if it fits, otherwise it
/// becomes a JPEG of falling quality and size. Returns the bytes and their media type.
pub fn resize_encoded_image(
    bytes: &[u8],
    media_type: &str,
    width: u32,
    height: u32,
    max_bytes: usize,
) -> Option<(Vec<u8>, &'static str)> {
    let decoded = decode_encoded_image(bytes, media_type)?;
    let mut current = downscale_rgba(&decoded, width, height);
    if media_type == "image/png" {
        let png = encode_png(&current);
        if !png.is_empty() && png.len() <= max_bytes {
            return Some((png, "image/png"));
        }
    }
    for _ in 0..4 {
        let pixels = on_white(&current);
        for quality in JPEG_QUALITIES {
            let jpeg = encode_jpeg(&current, &pixels, quality)?;
            if jpeg.len() <= max_bytes {
                return Some((jpeg, "image/jpeg"));
            }
        }
        let shrunk = |edge: u32| (f64::from(edge) * 0.85).round().max(1.0) as u32;
        let next = (shrunk(current.width()), shrunk(current.height()));
        if next == current.dimensions() {
            break;
        }
        current = downscale_rgba(&current, next.0, next.1);
    }
    None
}
