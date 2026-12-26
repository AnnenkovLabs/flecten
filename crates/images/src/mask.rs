//! Masks for the services that mark the area to change in white.

use std::io::Cursor;

use fl_base::Result;
use image::{ImageFormat, ImageReader, Limits, Rgb, RgbImage};

use crate::error::invalid;
use crate::types::ImageInput;

/// Caps the decoded pixels, which guards against decompression bombs.
const MAX_PIXELS: u64 = 64_000_000;

/// Turns transparent pixels white and opaque ones black.
pub fn white_mask(mask: &ImageInput) -> Result<ImageInput> {
    let bytes = painted(mask).ok_or_else(|| {
        invalid("the mask must be a PNG with transparent pixels where the picture may change")
    })?;
    Ok(ImageInput {
        bytes: bytes.into(),
        ..mask.clone()
    })
}

fn painted(mask: &ImageInput) -> Option<Vec<u8>> {
    if mask.media_type != "image/png" {
        return None;
    }
    let reader = || {
        let mut reader = ImageReader::with_format(Cursor::new(&mask.bytes), ImageFormat::Png);
        let mut limits = Limits::default();
        limits.max_alloc = Some(MAX_PIXELS * 8);
        reader.limits(limits);
        reader
    };
    let (width, height) = reader().into_dimensions().ok()?;
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return None;
    }
    let source = reader().decode().ok()?.into_rgba8();
    let painted = RgbImage::from_fn(width, height, |x, y| {
        let grey = 255 - source.get_pixel(x, y).0[3];
        Rgb([grey, grey, grey])
    });
    let mut bytes = Cursor::new(Vec::new());
    painted.write_to(&mut bytes, ImageFormat::Png).ok()?;
    Some(bytes.into_inner())
}
