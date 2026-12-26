//! The `web_fetch` and `web_search` tools.

mod charset;
mod client;
mod fetch;
mod guard;
mod html;
mod markdown;
mod results;
mod search;
mod tools;

pub use markdown::{Page, html_to_markdown};
pub use results::{html_to_text, parse_search_results};
pub use search::{
    SearchArgs, SearchExecution, execute_web_search, filter_by_domains, test_web_search_provider,
};
pub use tools::{web_fetch_tool, web_search_tool};
