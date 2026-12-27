//! What the head sees: resize, crop, blank private windows, JPEG. And what counts as new.

use crate::body::{Frame, Look, Rect, Refused, Window, WindowId};
#[path = "eyes/jpeg.rs"]
mod jpeg;

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use std::collections::HashSet;

/// The model's own limit on width times height.
const MAX_PIXELS: f64 = 1_690_000.0;
const MAX_ENLARGE: f64 = 2.0;
const PRIVATE_COLOR: [u8; 4] = [0x17, 0x13, 0x0F, 0xFF];
const CROSS_COLOR: [u8; 4] = [0xFF, 0x00, 0xAA, 0xFF];

/// A picture as the head gets it, and what part of the desktop it shows.
pub struct Pic {
    pub area: Rect,
    /// The whole screen or window that this is a part of.
    pub frame: Rect,
    pub window: Option<WindowId>,
    /// The windows as they stood when the picture was taken.
    pub windows: Vec<Window>,
    pub jpeg: Vec<u8>,
    /// Same pixels, same number.
    pub hash: u64,
}

/// Pixel box [x0, y0, x1, y1) of `part` in a frame of w by h pixels, at least one pixel big.
fn crop_box(part: Option<[i32; 4]>, w: u32, h: u32) -> [u32; 4] {
    let [l, t, r, b] = part.unwrap_or([0, 0, 1000, 1000]).map(|v| v.clamp(0, 1000) as u64);
    let lo = |v: u64, n: u32| ((v * n as u64 / 1000) as u32).min(n - 1);
    let hi = |v: u64, n: u32| ((v * n as u64).div_ceil(1000) as u32).clamp(1, n);
    let (x0, y0) = (lo(l, w), lo(t, h));
    [x0, y0, hi(r, w).max(x0 + 1), hi(b, h).max(y0 + 1)]
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h = 0x9E37_79B9_7F4A_7C15u64;
    let mut chunks = bytes.chunks_exact(8);
    for c in &mut chunks {
        h = (h ^ u64::from_le_bytes(c.try_into().unwrap())).wrapping_mul(0x9FB2_1C65_1E98_DF25).rotate_left(29);
    }
    for &b in chunks.remainder() {
        h = (h ^ b as u64).wrapping_mul(0x100_0000_01B3);
    }
    h
}

impl Pic {
    /// `part` is [left, top, right, bottom] in thousandths of the frame. `private` is in desktop coordinates.
    /// `cross` marks a point, in thousandths of the frame too.
    pub fn new(frame: &Frame, part: Option<[i32; 4]>, private: &[Rect], cross: Option<(f64, f64)>) -> Self {
        let (fw, fh) = (frame.w.max(1), frame.h.max(1));
        let [x0, y0, x1, y1] = crop_box(part, fw, fh);
        let (w, h) = (x1 - x0, y1 - y0);
        let (sx, sy) = (fw as f64 / frame.area.w, fh as f64 / frame.area.h);
        // Private rectangles in pixels of the crop.
        let blank: Vec<[usize; 4]> = private
            .iter()
            .map(|r| {
                let edge = |v: f64, from: f64, scale: f64, origin: u32, len: u32, up: bool| {
                    let p = (v - from) * scale;
                    ((if up { p.ceil() } else { p.floor() }) - origin as f64).clamp(0.0, len as f64) as usize
                };
                [
                    edge(r.x, frame.area.x, sx, x0, w, false),
                    edge(r.y, frame.area.y, sy, y0, h, false),
                    edge(r.x + r.w, frame.area.x, sx, x0, w, true),
                    edge(r.y + r.h, frame.area.y, sy, y0, h, true),
                ]
            })
            .filter(|[l, t, r, b]| r > l && b > t)
            .collect();
        // Only a picture with something to paint is copied, the others are read straight from the frame.
        let mut painted = Vec::new();
        let (pixels, stride, crop_x, crop_y): (&[u8], u32, u32, u32) = if blank.is_empty() && cross.is_none() {
            (&frame.rgba, fw, x0, y0)
        } else {
            for y in y0..y1 {
                let row = (y as usize * fw as usize + x0 as usize) * 4;
                painted.extend_from_slice(&frame.rgba[row..row + w as usize * 4]);
            }
            for [left, top, right, bottom] in blank {
                for y in top..bottom {
                    for p in painted[(y * w as usize + left) * 4..(y * w as usize + right) * 4].chunks_exact_mut(4) {
                        p.copy_from_slice(&PRIVATE_COLOR);
                    }
                }
            }
            if let Some((cx, cy)) = cross {
                let at = |v: f64, len: u32, from: u32| (v / 1000.0 * len as f64) as i32 - from as i32;
                let (cx, cy) = (at(cx, fw, x0), at(cy, fh, y0));
                let arm = (3..9).chain(-8..-2).flat_map(|along| [(along, 0), (along, 1), (0, along), (1, along)]);
                for (x, y) in arm.map(|(dx, dy)| (cx + dx, cy + dy)).filter(|&(x, y)| x >= 0 && y >= 0 && x < w as i32 && y < h as i32) {
                    let p = (y as usize * w as usize + x as usize) * 4;
                    painted[p..p + 4].copy_from_slice(&CROSS_COLOR);
                }
            }
            (&painted, w, 0, 0)
        };
        let scale = (MAX_PIXELS / (w as f64 * h as f64)).sqrt().min(MAX_ENLARGE);
        let (nw, nh) = (((w as f64 * scale) as u32).max(1), ((h as f64 * scale) as u32).max(1));
        // Bands of the picture are resized, hashed and encoded at the same time, one thread each.
        let rows = nh.div_ceil((nh / 128).clamp(1, 8)).next_multiple_of(jpeg::MCU);
        let source = ImageRef::new(stride, pixels.len() as u32 / 4 / stride, pixels, PixelType::U8x4).expect("pixels match size");
        let band = |i: u32| {
            let top = i * rows;
            let height = rows.min(nh - top);
            let ky = h as f64 / nh as f64;
            // The last band ends exactly at the bottom of the crop, floating point must not push it over.
            let from = top as f64 * ky;
            let options = ResizeOptions::new()
                .resize_alg(ResizeAlg::Convolution(FilterType::Bilinear))
                .crop(crop_x as f64, crop_y as f64 + from, w as f64, (height as f64 * ky).min(h as f64 - from));
            let mut dst = Image::new(nw, height, PixelType::U8x4);
            Resizer::new().resize(&source, &mut dst, &options).expect("same pixel type");
            (hash_bytes(dst.buffer()), jpeg::encode(dst.buffer(), nw, height))
        };
        let count = nh.div_ceil(rows);
        let results: Vec<(u64, Vec<u8>)> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..count).map(|i| scope.spawn(move || band(i))).collect();
            threads.into_iter().map(|t| t.join().expect("band thread")).collect()
        });
        let hash = hash_bytes(&results.iter().flat_map(|(h, _)| h.to_le_bytes()).collect::<Vec<u8>>());
        let jpeg = jpeg::join(results.into_iter().map(|(_, j)| j).collect(), nw, rows, nh);
        let area = Rect {
            x: frame.area.x + x0 as f64 / sx,
            y: frame.area.y + y0 as f64 / sy,
            w: w as f64 / sx,
            h: h as f64 / sy,
        };
        Pic { area, frame: frame.area, window: matches!(frame.look, Look::Window(_)).then(|| window_id(frame.look)), windows: Vec::new(), jpeg, hash }
    }
    /// Whether what stood at this point of the desktop still does. A press on coordinates read from this picture
    /// would otherwise go to whatever came there since.
    pub fn still_at(&self, (x, y): (f64, f64), now: &[Window]) -> Result<(), Refused> {
        if let Some(id) = self.window {
            // The press goes to this window even when it is covered: only its own place counts.
            let place = |list: &[Window]| list.iter().find(|w| w.id == id).map(|w| w.rect);
            return match place(now) {
                None => Err(Refused::Gone),
                there if there == place(&self.windows) => Ok(()),
                _ => Err(Refused::Moved),
            };
        }
        // Every system lists windows front first, so the first one here is what takes the press.
        let top = |list: &[Window]| list.iter()
            .find(|w| w.visible && x >= w.rect.x && x < w.rect.x + w.rect.w && y >= w.rect.y && y < w.rect.y + w.rect.h)
            .map(|w| (w.id, w.rect));
        let then = top(&self.windows);
        if then == top(now) { Ok(()) }
        else if then.is_some_and(|(id, _)| now.iter().all(|w| w.id != id)) { Err(Refused::Gone) }
        else { Err(Refused::Moved) }
    }
    /// Thousandths of this picture to desktop coordinates: the middle of that thousandth.
    pub fn to_desktop(&self, x: i32, y: i32) -> (f64, f64) {
        (self.area.x + (x as f64 + 0.5) / 1000.0 * self.area.w, self.area.y + (y as f64 + 0.5) / 1000.0 * self.area.h)
    }
    /// This point in thousandths of the whole screen or window.
    pub fn to_frame(&self, x: f64, y: f64) -> (f64, f64) {
        ((x - self.frame.x) / self.frame.w * 1000.0, (y - self.frame.y) / self.frame.h * 1000.0)
    }
    /// The other way, clamped to 0..=999.
    pub fn to_picture(&self, x: f64, y: f64) -> (i32, i32) {
        let to = |v: f64, from: f64, len: f64| ((v - from) / len * 1000.0).floor().clamp(0.0, 999.0) as i32;
        (to(x, self.area.x, self.area.w), to(y, self.area.y, self.area.h))
    }
}

fn window_id(look: Look) -> WindowId {
    match look {
        Look::Window(id) => id,
        Look::Screen => 0,
    }
}

/// Tells new content from content that only blinks. Keeps the hashes of everything seen since it was made.
pub struct Novelty {
    seen: HashSet<u64>,
}

impl Novelty {
    pub fn new() -> Self {
        Novelty { seen: HashSet::new() }
    }
    /// True when this exact content of the part was never seen before.
    pub fn feed(&mut self, frame: &Frame, part: Option<[i32; 4]>) -> bool {
        const STEP: usize = 4;
        let [x0, y0, x1, y1] = crop_box(part, frame.w.max(1), frame.h.max(1));
        let mut h = 0xCBF2_9CE4_8422_2325u64;
        for y in (y0..y1).step_by(STEP) {
            let row = y as usize * frame.w as usize * 4;
            for x in (x0..x1).step_by(STEP) {
                let p = row + x as usize * 4;
                h = (h ^ u32::from_le_bytes(frame.rgba[p..p + 4].try_into().unwrap()) as u64).wrapping_mul(0x100_0000_01B3);
            }
        }
        self.seen.insert(h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_wants_what_the_picture_showed() {
        let rect = Rect { x: 0.0, y: 0.0, w: 100.0, h: 100.0 };
        let window = |id, x| Window { id, app: String::new(), title: String::new(), rect: Rect { x, ..rect },
            visible: true, mine: false, user: false, agent: false };
        let frame = Frame { look: Look::Screen, area: rect, w: 2, h: 2, rgba: vec![0; 16] };
        let mut pic = Pic::new(&frame, None, &[], None);
        pic.windows = vec![window(1, 0.0), window(2, 200.0)];
        let at = (50.0, 50.0);
        assert_eq!(pic.still_at(at, &[window(1, 0.0), window(2, 300.0)]), Ok(()));
        assert_eq!(pic.still_at(at, &[window(3, 0.0), window(1, 0.0)]), Err(Refused::Moved));
        assert_eq!(pic.still_at(at, &[window(1, 60.0)]), Err(Refused::Moved));
        assert_eq!(pic.still_at(at, &[window(2, 200.0)]), Err(Refused::Gone));
        pic.window = Some(1);
        assert_eq!(pic.still_at(at, &[window(3, 0.0), window(1, 0.0)]), Ok(()));
        assert_eq!(pic.still_at(at, &[window(1, 1.0)]), Err(Refused::Moved));
        assert_eq!(pic.still_at(at, &[]), Err(Refused::Gone));
    }

    #[test]
    fn coordinates_round_trip_with_a_crop() {
        let frame = Frame {
            look: Look::Screen,
            area: Rect { x: 1280.0, y: 100.0, w: 1920.0, h: 1080.0 },
            w: 2880,
            h: 1620,
            rgba: vec![255; 2880 * 1620 * 4],
        };
        let pic = Pic::new(&frame, Some([250, 100, 800, 700]), &[], Some((500.0, 500.0)));
        assert!(pic.area.x > 1280.0 && pic.area.w < 1920.0);
        for v in 0..1000 {
            let (dx, dy) = pic.to_desktop(v, 999 - v);
            assert_eq!(pic.to_picture(dx, dy), (v, 999 - v));
            let (fx, fy) = pic.to_frame(dx, dy);
            assert!((frame.area.x + fx / 1000.0 * frame.area.w - dx).abs() < 1e-6 && (frame.area.y + fy / 1000.0 * frame.area.h - dy).abs() < 1e-6);
        }
    }
}
