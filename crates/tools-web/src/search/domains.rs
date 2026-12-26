//! Allowed and blocked domains of results.

use fl_proto::web_search::WebSearchHit;
use url::Url;

fn matches_domain(host: &str, pattern: &str) -> bool {
    let clean = pattern.trim().to_lowercase().replace("*.", "");
    !clean.is_empty()
        && host
            .strip_suffix(&clean)
            .is_some_and(|head| head.is_empty() || head.ends_with('.'))
}

/// Both lists without blanks and repeats, the configured one first.
pub(super) fn merge_domains(configured: &[String], per_call: &[String]) -> Vec<String> {
    let mut merged: Vec<String> = Vec::new();
    for item in configured.iter().chain(per_call) {
        let clean = item.trim();
        if !clean.is_empty() && !merged.iter().any(|known| known == clean) {
            merged.push(clean.to_owned());
        }
    }
    merged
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
