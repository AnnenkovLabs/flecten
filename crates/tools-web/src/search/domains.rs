//! Allowed and blocked domains of results.

use fl_proto::web_search::WebSearchHit;
use url::Url;

/// The host a pattern names, in the form addresses have it: `https://*.Site.com/docs` is `site.com`,
/// a name with other letters its `xn--` form. What names no host stays as written.
fn host_of(pattern: &str) -> String {
    let written = pattern.trim().to_lowercase().replace("*.", "");
    let bare = written.trim_matches('.');
    let parsed = if bare.contains("://") {
        Url::parse(bare)
    } else {
        Url::parse(&format!("http://{bare}"))
    };
    let host = parsed
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned));
    host.map_or(written, |host| host.trim_end_matches('.').to_owned())
}

fn matches_domain(host: &str, pattern: &str) -> bool {
    let clean = host_of(pattern);
    !clean.is_empty()
        && host
            .strip_suffix(&clean)
            .is_some_and(|head| head.is_empty() || head.ends_with('.'))
}

/// Both lists without blanks and repeats, the configured one first.
pub(super) fn merge_domains(configured: &[String], per_call: &[String]) -> Vec<String> {
    let mut merged: Vec<String> = Vec::new();
    for item in configured.iter().chain(per_call) {
        let clean = host_of(item);
        if !clean.is_empty() && !merged.contains(&clean) {
            merged.push(clean);
        }
    }
    merged
}

/// The query with its allowed domains as `site:` operators, for a service that takes no list.
pub(super) fn scoped_query(query: &str, allowed: &[String]) -> String {
    let sites: Vec<String> = allowed.iter().map(|host| format!("site:{host}")).collect();
    match sites.len() {
        0 => query.to_owned(),
        1 => format!("{query} {}", sites[0]),
        _ => format!("{query} ({})", sites.join(" OR ")),
    }
}

/// The results on allowed and not blocked domains. With a filter, a result without a host is out.
pub fn filter_by_domains(
    results: Vec<WebSearchHit>,
    allowed: &[String],
    blocked: &[String],
) -> Vec<WebSearchHit> {
    let used = |list: &[String]| list.iter().any(|domain| !domain.trim().is_empty());
    if !used(allowed) && !used(blocked) {
        return results;
    }
    results
        .into_iter()
        .filter(|hit| {
            let url = Url::parse(&hit.url).ok();
            let Some(host) = url.as_ref().and_then(Url::host_str) else {
                return false;
            };
            let host = host.to_lowercase();
            let within = |list: &[String]| list.iter().any(|d| matches_domain(&host, d));
            !within(blocked) && (!used(allowed) || within(allowed))
        })
        .collect()
}
