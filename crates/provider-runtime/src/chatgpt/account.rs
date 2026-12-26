//! What one account sends, and what the settings may know about it.

use fl_base::time::now_ms;
use fl_proto::chatgpt::{ChatGptAccount, ChatGptAccountState, ChatGptPriority};
use fl_provider_wire::{HeaderMap, HeaderName, HeaderValue, USER_AGENT};

use super::limits::AccountLimit;
use super::store::StoredAccount;

pub(super) fn account_headers(account: &StoredAccount) -> HeaderMap {
    let bearer = format!("Bearer {}", account.access_token);
    [
        ("authorization", bearer.as_str()),
        ("chatgpt-account-id", account.account_id.as_str()),
        ("originator", "flecten"),
        ("user-agent", USER_AGENT),
    ]
    .into_iter()
    .filter_map(|(name, value)| {
        let value = HeaderValue::from_str(value).ok()?;
        Some((HeaderName::from_static(name), value))
    })
    .collect()
}

/// What the settings and the sidebar may know about an account: never a token.
pub fn account_view(account: &StoredAccount, limit: Option<&AccountLimit>) -> ChatGptAccount {
    let limited_until = limit
        .and_then(|limit| limit.limited)
        .map(|(until, _)| until)
        .filter(|until| !account.is_signed_out() && *until > now_ms() as f64);
    let state = if account.is_signed_out() {
        ChatGptAccountState::SignedOut
    } else if limited_until.is_some() {
        ChatGptAccountState::Limited
    } else {
        ChatGptAccountState::Ready
    };
    ChatGptAccount {
        id: account.id.clone(),
        email: account.email.clone(),
        plan: account.plan.clone(),
        priority: account.priority.unwrap_or(ChatGptPriority::Normal),
        state,
        windows: limit.map(|limit| limit.windows.clone()).unwrap_or_default(),
        limited_until,
    }
}
