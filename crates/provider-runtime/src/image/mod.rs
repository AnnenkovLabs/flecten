//! Images that fit what a provider accepts.

mod codec;
mod scale;
mod sizing;

pub use codec::{
    decode_encoded_image, downscale_rgba, encode_png, jpeg_exif_orientation, resize_encoded_image,
};
pub use scale::{
    MAX_INLINE_IMAGES, is_anthropic_image_target, max_image_raw_bytes, scale_image_part,
    scale_request_images,
};
pub use sizing::{
    TargetImageSize, VisionSizingProfile, estimate_image_tokens, target_image_size,
    vision_sizing_profile,
};
