//! The size in pixels for a shape and a resolution class.

const MAX_EDGE: f64 = 3840.0;
const AREA_4K: f64 = 3840.0 * 2160.0;

/// Width and height, both multiples of 16, within the longest edge and the 4K area.
pub fn frame_size(
    aspect_ratio: Option<&str>,
    resolution: Option<&str>,
    fallback: Option<&str>,
) -> (u32, u32) {
    let mut sides = aspect_ratio.unwrap_or("1:1").split(':');
    let mut side = || {
        sides
            .next()
            .and_then(|side| side.parse::<f64>().ok())
            .unwrap_or(1.0)
    };
    let ratio = side() / side();
    let area = match resolution.or(fallback).unwrap_or("1K") {
        "4K" => AREA_4K,
        "2K" => 2048.0 * 2048.0,
        _ => 1024.0 * 1024.0,
    };
    let width = (area * ratio).sqrt();
    let height = width / ratio;
    let down = |value: f64| (value / 16.0).floor() * 16.0;
    let near = |value: f64| (value / 16.0).round() * 16.0;

    let (width, height) = if width > MAX_EDGE {
        (MAX_EDGE, down(MAX_EDGE / ratio))
    } else if height > MAX_EDGE {
        (down(MAX_EDGE * ratio), MAX_EDGE)
    } else if near(width) * near(height) > AREA_4K {
        (down(width), down(height))
    } else {
        (near(width), near(height))
    };
    (width as u32, height as u32)
}
