//! Addresses of a provider.

use fl_base::strings::{trim, trim_trailing_slashes};
use fl_proto::provider_url::clean_provider_base_url;

/// The base of an address as a person typed or pasted it.
pub fn normalize_base_url(base_url: &str) -> String {
    clean_provider_base_url(base_url).map_or_else(
        |_| trim_trailing_slashes(trim(base_url)).to_owned(),
        |cleaned| cleaned.base_url,
    )
}

/// The address of `path`; a base that ends with `/v1` does not get it twice.
pub fn endpoint(base_url: &str, path: &str) -> String {
    let base = normalize_base_url(base_url);
    let path = path.strip_prefix('/').unwrap_or(path);
    match path.strip_prefix("v1/") {
        Some(rest) if base.ends_with("/v1") => format!("{base}/{rest}"),
        _ => format!("{base}/{path}"),
    }
}
