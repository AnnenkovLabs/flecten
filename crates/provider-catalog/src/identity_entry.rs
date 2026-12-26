//! One catalog entry prepared for matching.

use fl_base::strings::trim_trailing_slashes;
use fl_config::ModelConfig;
use fl_proto::model_identity::{base_identity, model_identity};

pub(crate) struct Entry<'a> {
    pub id: &'a str,
    pub id_key: String,
    pub canonical_key: Option<String>,
    pub base_key: String,
    pub canonical_base_key: Option<String>,
    pub model: &'a ModelConfig,
    /// Position in `ModelIndex::providers`.
    pub provider: Option<usize>,
}

impl<'a> Entry<'a> {
    pub(crate) fn new(id: &'a str, model: &'a ModelConfig, provider: Option<usize>) -> Self {
        let canonical = model.canonical_id.as_deref().filter(|id| !id.is_empty());
        Self {
            id,
            id_key: model_identity(id),
            canonical_key: canonical.map(model_identity),
            base_key: base_identity(id),
            canonical_base_key: canonical.map(base_identity),
            model,
            provider,
        }
    }
}

pub(crate) struct Provider {
    pub identity: String,
    pub endpoints: Vec<String>,
}

pub(crate) fn endpoint_of(base_url: &str) -> String {
    match url::Url::parse(base_url) {
        Ok(url) => format!(
            "{}{}",
            url.origin().ascii_serialization(),
            trim_trailing_slashes(url.path())
        ),
        Err(_) => trim_trailing_slashes(base_url).to_owned(),
    }
}
