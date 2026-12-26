//! Web search through the provider the settings name, with its fallbacks.

mod adapters;
mod domains;
mod http;
mod provider;
mod run;

pub use domains::filter_by_domains;
pub use run::{SearchArgs, SearchExecution, execute_web_search, test_web_search_provider};
