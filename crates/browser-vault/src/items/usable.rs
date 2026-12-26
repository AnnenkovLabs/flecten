//! The logins that fit a page.

use fl_base::time::now_ms;
use fl_proto_services::browser::{LoginUse, MAIN_PROFILE};

use crate::data::{Item, Passkey, VaultData};
use crate::sites::{host_of, is_under};

/// A login the engine may act with, its password included unless the person keeps it to themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsableLogin {
    pub id: String,
    pub title: String,
    /// The saved site that covers the asked host.
    pub site: String,
    pub username: String,
    pub use_: LoginUse,
    /// Set when it belongs to one profile; in another it comes without its password.
    pub profile: Option<String>,
    pub password: Option<String>,
    pub has_code: bool,
    pub passkeys: Vec<UsablePasskey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsablePasskey {
    pub rp_id: String,
    pub user_name: String,
}

/// The places of the logins saved for exactly this host or a parent domain of it, with the site
/// that covers it. The closest comes first, then the one used last.
pub(crate) fn items_for(data: &VaultData, host: &str) -> Vec<(usize, String)> {
    let wanted = host_of(host);
    let site_of = |item: &Item| {
        let sites = item.sites.iter().filter(|site| is_under(&wanted, site));
        // The first of equally long ones.
        sites.rev().max_by_key(|site| site.len()).cloned()
    };
    let items = data.items.iter().enumerate();
    let mut found: Vec<_> = items
        .filter_map(|(at, item)| Some((at, site_of(item)?)))
        .collect();
    found.sort_by_key(|(at, site)| {
        std::cmp::Reverse((site.len(), data.items[*at].used_at.unwrap_or(0)))
    });
    found
}

/// The logins of `profile` first, those of other profiles last and without secrets.
pub(crate) fn use_items(
    data: &mut VaultData,
    host: &str,
    profile: Option<&str>,
) -> Vec<UsableLogin> {
    let profile = profile.unwrap_or(MAIN_PROFILE);
    let rank = |item: &Item| match item.profile.as_deref() {
        Some(own) if own == profile => 0,
        None => 1,
        Some(_) => 2,
    };
    let mut found = items_for(data, host);
    found.sort_by_key(|(at, _)| rank(&data.items[*at]));
    let usable = found.into_iter().map(|(at, site)| {
        let item = &mut data.items[at];
        let is_open = item.use_ != LoginUse::Never && rank(item) < 2;
        if is_open {
            item.used_at = Some(now_ms());
        }
        let key = |key: &Passkey| UsablePasskey {
            rp_id: key.rp_id.clone(),
            user_name: key.user_name.clone(),
        };
        UsableLogin {
            id: item.id.clone(),
            title: item.title.clone(),
            site,
            username: item.username.clone(),
            use_: item.use_,
            profile: item.profile.clone(),
            password: item
                .password
                .clone()
                .filter(|password| is_open && !password.is_empty()),
            has_code: item.totp.is_some(),
            passkeys: item.passkeys.iter().map(key).collect(),
        }
    });
    usable.collect()
}
