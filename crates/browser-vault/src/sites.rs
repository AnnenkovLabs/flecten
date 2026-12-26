//! The hosts that logins belong to.

use std::collections::HashSet;
use std::net::IpAddr;

use fl_base::strings::locale_compare;
use fl_proto_services::browser::LoginSite;
use indexmap::IndexMap;
use url::Url;

/// The host of a cookie domain or password entry, without the leading dot and `www.`.
pub fn host_of(domain: &str) -> String {
    let host = domain.to_lowercase();
    let host = host.strip_prefix('.').unwrap_or(&host);
    host.strip_prefix("www.").unwrap_or(host).to_owned()
}

/// `host_of` for a web address; nothing for any other.
pub fn host_of_url(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    let host = matches!(url.scheme(), "http" | "https").then(|| url.host_str())??;
    Some(host_of(host)).filter(|host| !host.is_empty())
}

/// Whether `host` is the site or a part of it.
pub fn is_under(host: &str, site: &str) -> bool {
    host.strip_suffix(site)
        .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// The first of `sites` that covers the host.
pub(crate) fn under_any<'a>(host: &str, sites: &'a [String]) -> Option<&'a String> {
    sites.iter().find(|site| is_under(host, site))
}

/// Counts entries per site. A host whose parent domain is itself among the hosts is counted under
/// that parent. `others` are listed even without an entry.
pub(crate) fn fold_sites(
    cookies: &[String],
    passwords: &[String],
    others: &[String],
) -> Vec<LoginSite> {
    let known: HashSet<&str> = [cookies, passwords, others]
        .into_iter()
        .flatten()
        .map(String::as_str)
        .collect();
    let root = |host: &str| -> String {
        if host.parse::<IpAddr>().is_ok() {
            return host.to_owned();
        }
        let parents = host.rmatch_indices('.').map(|(at, _)| &host[at + 1..]);
        parents
            .into_iter()
            .find(|parent| known.contains(parent))
            .unwrap_or(host)
            .to_owned()
    };
    let mut found: IndexMap<String, LoginSite> = IndexMap::new();
    let mut count = |hosts: &[String], add: fn(&mut LoginSite)| {
        for host in hosts {
            let site = root(host);
            add(found.entry(site.clone()).or_insert(LoginSite {
                site,
                cookies: 0,
                passwords: 0,
            }));
        }
    };
    count(cookies, |site| site.cookies += 1);
    count(passwords, |site| site.passwords += 1);
    count(others, |_| {});
    let mut sites: Vec<LoginSite> = found.into_values().collect();
    sites.sort_by(|a, b| locale_compare(&a.site, &b.site));
    sites
}
