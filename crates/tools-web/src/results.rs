//! The results page of DuckDuckGo.

use fl_proto::web_search::WebSearchHit;

use crate::html::{Scanner, Token, collapse_inline, decode_entities, is_space};

const BLOCKS: &str = "address article aside blockquote br dd div dl dt fieldset figcaption figure \
    footer form h1 h2 h3 h4 h5 h6 header hr li main nav ol p pre section table td th tr ul";

/// The title and the visible text of a piece of HTML, one block per line.
pub fn html_to_text(html: &str) -> (String, String) {
    let mut scanner = Scanner::new(html);
    let mut title = String::new();
    let mut out = String::new();
    while let Some(token) = scanner.next() {
        let tag = match token {
            Token::Text(raw) => {
                out.push_str(&decode_entities(raw));
                continue;
            }
            Token::Tag(tag) => tag,
        };
        let name = tag.name.as_str();
        if !tag.closing
            && !tag.self_closing
            && ["script", "style", "noscript", "template"].contains(&name)
        {
            scanner.take_element(name);
        } else if !tag.closing && name == "title" {
            title = collapse_inline(&decode_entities(scanner.take_element("title")));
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
    let mut scanner = Scanner::new(html);
    let mut results = Vec::new();
    let mut pending: Option<WebSearchHit> = None;
    while results.len() < max {
        let Some(token) = scanner.next() else {
            break;
        };
        let Token::Tag(tag) = token else {
            continue;
        };
        if tag.closing || tag.self_closing {
            continue;
        }
        let class = tag.attribute("class").unwrap_or_default();
        let has = |wanted: &str| class.split(is_space).any(|name| name == wanted);
        if has("result__a") {
            results.extend(pending.take());
            let title = collapse_inline(&html_to_text(scanner.take_element(&tag.name)).1);
            let url = result_url(&tag.attribute("href").unwrap_or_default());
            pending = Some(WebSearchHit {
                title,
                url,
                snippet: String::new(),
            });
        } else if has("result__snippet")
            && let Some(mut hit) = pending.take()
        {
            hit.snippet = collapse_inline(&html_to_text(scanner.take_element(&tag.name)).1);
            results.push(hit);
        }
    }
    results.extend(pending);
    results.truncate(max);
    results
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
