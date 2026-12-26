//! What is known about providers and their models: the public catalogs with their cache, the
//! models a provider lists itself, matching one to the other, and what kind of gateway answers.

mod actualize;
mod agent_one;
mod auto;
mod auto_choice;
mod catalog;
mod discovery;
mod discovery_cost;
mod discovery_models;
mod explicit;
mod fetch;
mod fetch_headers;
mod gateway;
mod gateway_signals;
mod identity;
mod identity_entry;
mod local;
mod lookup;
mod mapping;
mod metadata;
mod models_dev;
mod names;
mod routing;
mod scan;
mod source;
mod wanted;

pub use actualize::{ActualizeOptions, ActualizeResult, ModelDiffEntry, actualize_models};
pub use agent_one::{load_agent_one, parse_agent_one};
pub use catalog::{
    CatalogStatus, catalog_providers, catalog_status, load_models_dev, provider_from_catalog,
    sync_catalog,
};
pub use discovery::{DiscoverInput, DiscoverResult, discover_provider};
pub use fl_proto::model_name::format_model_name;
pub use gateway::{GatewayDetectionOptions, inspect_provider_gateway};
pub use identity::{find_fallback_model, find_model};
pub use lookup::{find_catalog_model, find_catalog_models};
pub use metadata::{ModelMetadata, model_metadata};
pub use models_dev::CatalogProvider;
pub use names::{is_chat_model, provider_name_from_url};
pub use source::{
    CACHE_TTL, CatalogLoadOptions, CatalogSource, cache_path, catalog_last_error,
    is_cache_older_than, is_cache_stale, reset_catalog_cache,
};
