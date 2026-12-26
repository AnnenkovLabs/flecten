//! Turns settings into a working model provider: keys, routing per model, failover, the ChatGPT
//! sign-in, images that fit the provider, and the checks of a connection.

mod chatgpt;
mod image;
mod probe;
mod provider_test;
mod registry;

pub use ::image::RgbaImage;
pub use chatgpt::{
    AccountLimit, CHATGPT_ENDPOINTS, ChatGptCall, ChatGptEndpoints, ChatGptLoginComplete,
    ChatGptPool, SIGN_IN_MESSAGE, StoredAccount, StoredAccounts, account_view, chatgpt_pool,
    fetch_chatgpt_models, read_accounts, read_usage_limit, update_accounts, window_kind,
    windows_from_headers,
};
pub use fl_provider_protocols::{EffortEndpoint, keeps_cache_on_effort_change};
pub use fl_provider_wire::is_secret_header;
pub use image::{
    MAX_INLINE_IMAGES, TargetImageSize, VisionSizingProfile, decode_encoded_image, downscale_rgba,
    encode_png, estimate_image_tokens, is_anthropic_image_target, jpeg_exif_orientation,
    max_image_raw_bytes, resize_encoded_image, scale_image_part, scale_request_images,
    target_image_size, vision_sizing_profile,
};
pub use probe::ProbeResult;
pub use provider_test::ProviderTestResult;
pub use registry::{
    ProtectionFactory, ProviderListing, ProviderRegistry, invalidate_provider_authorization,
    list_providers, resolve_api_key,
};
