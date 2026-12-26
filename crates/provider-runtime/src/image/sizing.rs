//! The pixel size a vision encoder of a provider reads best.

use fl_config::Protocol;

/// How a provider counts the tokens of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisionSizingProfile {
    OpenaiTile,
    OpenaiPatch,
    Anthropic,
    Gemini,
}

impl VisionSizingProfile {
    /// The stable name, part of the key of cached copies.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenaiTile => "openai-tile",
            Self::OpenaiPatch => "openai-patch",
            Self::Anthropic => "anthropic",
            Self::Gemini => "gemini",
        }
    }
}

/// The size a picture should be sent in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetImageSize {
    pub width: u32,
    pub height: u32,
    pub profile: VisionSizingProfile,
    pub estimated_tokens: u64,
}

const MIN_RESIZE_EDGE: u32 = 256;
/// Never shrink more than 20% solely to cross a tile cliff.
const TILE_CLIFF_MIN_SCALE: f64 = 0.8;

const OPENAI_PATCH_PREFIXES: [&str; 6] = [
    "gpt-5",
    "gpt-6",
    "gpt-7",
    "gpt-4.1-mini",
    "gpt-4.1-nano",
    "o4-mini",
];

/// Whether the model id names a Claude model, whatever serves it.
pub(super) fn is_claude(model_id: &str) -> bool {
    let normalized = model_id.trim().to_lowercase();
    let leaf = normalized.rsplit('/').next().unwrap_or_default().trim();
    normalized.starts_with("anthropic/") || leaf.starts_with("claude")
}

/// The counting rule for a model behind a protocol.
pub fn vision_sizing_profile(protocol: Protocol, model_id: &str) -> VisionSizingProfile {
    if protocol == Protocol::AnthropicMessages {
        return VisionSizingProfile::Anthropic;
    }
    if protocol == Protocol::Gemini {
        return VisionSizingProfile::Gemini;
    }
    if is_claude(model_id) {
        return VisionSizingProfile::Anthropic;
    }
    let normalized = model_id.trim().to_lowercase();
    let leaf = normalized.rsplit('/').next().unwrap_or_default().trim();
    if OPENAI_PATCH_PREFIXES
        .iter()
        .any(|prefix| leaf.starts_with(prefix))
    {
        VisionSizingProfile::OpenaiPatch
    } else {
        VisionSizingProfile::OpenaiTile
    }
}

/// The tokens a picture of this size costs.
pub fn estimate_image_tokens(width: u32, height: u32, profile: VisionSizingProfile) -> u64 {
    if width == 0 || height == 0 {
        return 0;
    }
    let tiles = |edge: u32| u64::from(width.div_ceil(edge)) * u64::from(height.div_ceil(edge));
    match profile {
        VisionSizingProfile::OpenaiTile => 85 + 170 * tiles(512),
        VisionSizingProfile::OpenaiPatch => tiles(32),
        VisionSizingProfile::Anthropic => tiles(28),
        VisionSizingProfile::Gemini if width <= 384 && height <= 384 => 258,
        VisionSizingProfile::Gemini => tiles(768) * 258,
    }
}

fn round(value: f64) -> u32 {
    value.round().max(1.0) as u32
}

fn scaled(width: u32, height: u32, scale: f64) -> (u32, u32) {
    (
        round(f64::from(width) * scale),
        round(f64::from(height) * scale),
    )
}

/// Shrinks a little where that saves a whole row or column of tiles.
fn snap_tile_cliff(width: u32, height: u32, tile: u32, profile: VisionSizingProfile) -> (u32, u32) {
    let base = estimate_image_tokens(width, height, profile);
    // (tokens, scale, width, height)
    let mut best: Option<(u64, f64, u32, u32)> = None;
    let mut consider = |scale: f64, size: (u32, u32)| {
        let tokens = estimate_image_tokens(size.0, size.1, profile);
        let better = best
            .is_none_or(|(least, kept, ..)| tokens < least || (tokens == least && scale > kept));
        if scale >= TILE_CLIFF_MIN_SCALE && tokens < base && better {
            best = Some((tokens, scale, size.0, size.1));
        }
    };
    if width > tile && !width.is_multiple_of(tile) {
        let target = width / tile * tile;
        let scale = f64::from(target) / f64::from(width);
        consider(scale, (target, round(f64::from(height) * scale)));
    }
    if height > tile && !height.is_multiple_of(tile) {
        let target = height / tile * tile;
        let scale = f64::from(target) / f64::from(height);
        consider(scale, (round(f64::from(width) * scale), target));
    }
    best.map_or((width, height), |(.., width, height)| (width, height))
}

/// Fits an edge and an area limit, on whole patches.
fn snap_patch_grid(
    width: u32,
    height: u32,
    max_edge: u32,
    max_pixels: u32,
    patch: u32,
) -> (u32, u32) {
    let edge = f64::from(max_edge) / f64::from(width.max(height));
    let area = (f64::from(max_pixels) / (f64::from(width) * f64::from(height))).sqrt();
    let scale = edge.min(area).min(1.0);
    let (mut next_width, mut next_height) = if scale < 1.0 {
        scaled(width, height, scale)
    } else {
        (width, height)
    };
    if next_width >= MIN_RESIZE_EDGE {
        next_width = next_width / patch * patch;
    }
    if next_height >= MIN_RESIZE_EDGE {
        next_height = next_height / patch * patch;
    }
    (next_width.max(1), next_height.max(1))
}

/// The best size for the encoder of a provider. It never enlarges, and pictures of at most
/// 256 pixels on both sides stay as they are.
pub fn target_image_size(
    width: u32,
    height: u32,
    protocol: Protocol,
    model_id: &str,
) -> TargetImageSize {
    let profile = vision_sizing_profile(protocol, model_id);
    let sized = |width, height| TargetImageSize {
        width,
        height,
        profile,
        estimated_tokens: estimate_image_tokens(width, height, profile),
    };
    if width == 0 || height == 0 || width.max(height) <= MIN_RESIZE_EDGE {
        return sized(width, height);
    }
    let fit = |width: u32, height: u32, limit: u32, edge: u32| {
        if edge > limit {
            scaled(width, height, f64::from(limit) / f64::from(edge))
        } else {
            (width, height)
        }
    };
    let (next_width, next_height) = match profile {
        VisionSizingProfile::OpenaiTile => {
            let boxed = fit(width, height, 2048, width.max(height));
            let short = fit(boxed.0, boxed.1, 768, boxed.0.min(boxed.1));
            snap_tile_cliff(short.0, short.1, 512, profile)
        }
        // 32px patches, a budget of 1536 patches and at most 1536px on the long edge.
        VisionSizingProfile::OpenaiPatch => {
            snap_patch_grid(width, height, 1536, 1536 * 32 * 32, 32)
        }
        // 28px patches, at most 1568px on the long edge, about 1.19 MP.
        VisionSizingProfile::Anthropic => snap_patch_grid(width, height, 1568, 1092 * 1092, 28),
        // 768px tiles and at most two of them on the long edge.
        VisionSizingProfile::Gemini => {
            let boxed = fit(width, height, 1536, width.max(height));
            snap_tile_cliff(boxed.0, boxed.1, 768, profile)
        }
    };
    sized(next_width.clamp(1, width), next_height.clamp(1, height))
}
