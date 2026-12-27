//! The results page of DuckDuckGo, and the visible text of HTML.

use fl_proto::web_search::WebSearchHit;
use url::Url;

use crate::html::{Token, collapse_inline, is_space, tokens};

const BLOCKS: &str = "address article aside blockquote br dd div dl dt fieldset figcaption figure \
    footer form h1 h2 h3 h4 h5 h6 header hr li main nav ol p pre section table td th tr ul";

/// The title and the visible text of a piece of HTML, one block per line.
pub fn html_to_text(html: &str) -> (String, String) {
    let tokens = tokens(html);
    visible(&tokens, 0, tokens.len())
}

/// `html_to_text` of the tokens between `from` and `to`.
fn visible(tokens: &[Token], from: usize, to: usize) -> (String, String) {
    let mut title = String::new();
    let mut out = String::new();
    let mut at = from;
    while at < to {
        let token = &tokens[at];
        at += 1;
        let tag = match token {
            Token::Text(text) => {
                out.push_str(text);
                continue;
            }
            Token::Tag(tag) => tag,
        };
        let name = tag.name.as_str();
        let opens = !tag.closing && !tag.self_closing;
        if opens && ["script", "style", "noscript", "template"].contains(&name) {
            match tag.end {
                Some(end) => at = end + 1,
                // As in a browser, what follows an open script is all code.
                None if matches!(name, "script" | "style") => break,
                None => {}
            }
        } else if opens && name == "title" {
            let end = tag.end.unwrap_or(to);
            title = collapse_inline(&visible(tokens, at, end).1);
            at = end;
        } else if BLOCKS.split_ascii_whitespace().any(|block| block == name) {
            out.push('\n');
        }
    }
    let lines: Vec<String> = out
        .split('\n')
        .map(collapse_inline)
        .filter(|line| !line.is_empty())
        .collect();
    (title, lines.join("\n"))
}

/// The results of a DuckDuckGo HTML page, at most `max`.
pub fn parse_search_results(html: &str, max: usize) -> Vec<WebSearchHit> {
    read_results_page(html, max).unwrap_or_default()
}

/// Nothing when the page is not a results page: a bot check, a login form, a changed layout.
pub(crate) fn read_results_page(html: &str, max: usize) -> Option<Vec<WebSearchHit>> {
    let tokens = tokens(html);
    let mut results = Vec::new();
    let mut pending: Option<WebSearchHit> = None;
    // The list of results, which the page has also when it found nothing.
    let mut listed = false;
    let mut at = 0;
    while results.len() < max {
        let Some(token) = tokens.get(at) else {
            break;
        };
        at += 1;
        let Token::Tag(tag) = token else {
            continue;
        };
        if tag.closing || tag.self_closing {
            continue;
        }
        let class = tag.attribute("class").unwrap_or_default();
        let has = |wanted: &str| class.split(is_space).any(|name| name == wanted);
        listed |= tag.attribute("id") == Some("links") || has("no-results");
        let end = tag.end.unwrap_or(tokens.len());
        let text = || collapse_inline(&visible(&tokens, at, end).1);
        if has("result--ad") {
            at = end;
        } else if has("result__a") {
            listed = true;
            let url = result_url(tag.attribute("href").unwrap_or_default());
            let title = text();
            at = end;
            if !is_ad(&url) {
                results.extend(pending.take());
                pending = Some(WebSearchHit {
                    title,
                    url,
                    snippet: String::new(),
                });
            }
        } else if has("result__snippet")
            && let Some(mut hit) = pending.take()
        {
            hit.snippet = text();
            at = end;
            results.push(hit);
        }
    }
    results.extend(pending);
    results.truncate(max);
    listed.then_some(results)
}

/// Ads go through their own redirect of DuckDuckGo.
fn is_ad(url: &str) -> bool {
    Url::parse(url)
        .is_ok_and(|url| url.host_str() == Some("duckduckgo.com") && url.path() == "/y.js")
}

/// DuckDuckGo links through itself; the target is in `uddg`.
fn result_url(href: &str) -> String {
    let href = fl_base::strings::trim(href);
    let value = if href.starts_with("//") {
        format!("https:{href}")
    } else if href.starts_with('/') {
        format!("https://duckduckgo.com{href}")
    } else {
        href.to_owned()
    };
    if value.contains("duckduckgo.com/l/")
        && let Some((_, encoded)) = value.split_once("uddg=")
    {
        let encoded = encoded.split('&').next().unwrap_or_default();
        return percent_decode(encoded).unwrap_or_else(|| encoded.to_owned());
    }
    value
}

/// Nothing for a broken escape or for bytes that are no UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let mut parts = text.split('%');
    let mut out = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let hex = part
            .get(..2)
            .filter(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit()))?;
        out.push(u8::from_str_radix(hex, 16).ok()?);
        out.extend_from_slice(&part.as_bytes()[2..]);
    }
    String::from_utf8(out).ok()
}
