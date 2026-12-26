//! Signing in with ChatGPT: the accounts, their limits and the requests made with them.

mod account;
mod limits;
mod models;
mod oauth;
mod pool;
mod requests;
mod store;
mod stream;
mod tokens;

pub use account::account_view;
pub use limits::{AccountLimit, read_usage_limit, window_kind, windows_from_headers};
pub use models::fetch_chatgpt_models;
pub use oauth::ChatGptLoginComplete;
pub use pool::{CHATGPT_ENDPOINTS, ChatGptEndpoints, ChatGptPool, SIGN_IN_MESSAGE, chatgpt_pool};
pub use requests::ChatGptCall;
pub use store::{StoredAccount, StoredAccounts, read_accounts, update_accounts};

pub(crate) use stream::chatgpt_stream;
