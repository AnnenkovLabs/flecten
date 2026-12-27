//! HTML as Markdown, without navigation, footers and what the page hides.

mod writer;

use url::Url;

use crate::html::{Tag, Token, collapse_inline, tokens};
use writer::Writer;

const DROPPED: [&str; 8] = [
    "script", "style", "noscript", "template", "svg", "nav", "footer", "aside",
];

/// A page as the model reads it.
pub struct Page {
    pub title: String,
    pub markdown: String,
}

/// Converts HTML to Markdown and keeps headings, links, lists, tables and code blocks.
pub fn html_to_markdown(html: &str, base_url: Option<&str>) -> Page {
    let page_url = base_url.and_then(|url| Url::parse(url).ok());
    let mut base = None;
    let tokens = tokens(html);
    let mut writer = Writer::default();
    let mut title = String::new();
    let mut at = 0;
    while let Some(token) = tokens.get(at) {
        at += 1;
        let tag = match token {
            Token::Text(text) => {
                writer.text(text);
                continue;
            }
            Token::Tag(tag) => tag,
        };
        let name = tag.name.as_str();
        let opens = !tag.closing && !tag.self_closing;
        if opens && (DROPPED.contains(&name) || hidden(tag)) {
            match tag.end {
                Some(end) => at = end + 1,
                // As in a browser, what follows an open script is all code. Another element
                // without its end tag drops nothing: the rest of the page would go with it.
                None if matches!(name, "script" | "style") => break,
                None => {}
            }
        } else if opens && name == "title" {
            let end = tag.end.unwrap_or(tokens.len());
            let text = tokens[at..end].iter().filter_map(|token| match token {
                Token::Text(text) => Some(text.as_str()),
                Token::Tag(_) => None,
            });
            title = collapse_inline(&text.collect::<String>());
            at = end;
        } else if name == "base" && base.is_none() {
            let href = tag.attribute("href");
            base = href.and_then(|href| page_url.as_ref()?.join(href).ok());
        } else {
            let base = base.as_ref().or(page_url.as_ref());
            element(&mut writer, tag, base);
        }
    }
    Page {
        title,
        markdown: writer.finish(),
    }
}

/// Whether the page says that its reader does not see the element.
fn hidden(tag: &Tag) -> bool {
    // A hidden page as a whole waits for a script that shows it.
    if matches!(tag.name.as_str(), "html" | "body") {
        return false;
    }
    // `until-found` is shown to who searches the page.
    let attribute = tag.attribute("hidden");
    if attribute.is_some_and(|value| !value.eq_ignore_ascii_case("until-found")) {
        return true;
    }
    let style = tag.attribute("style").unwrap_or_default();
    style.split(';').any(|declaration| {
        let Some((property, value)) = declaration.split_once(':') else {
            return false;
        };
        let value = value.split('!').next().unwrap_or_default().trim();
        let is = |name: &str, hides: &str| {
            property.trim().eq_ignore_ascii_case(name) && value.eq_ignore_ascii_case(hides)
        };
        is("display", "none") || is("visibility", "hidden")
    })
}

fn element(writer: &mut Writer, tag: &Tag, base: Option<&Url>) {
    let open = !tag.closing;
    match tag.name.as_str() {
        "pre" => writer.pre(open),
        "code" => writer.code(open),
        "a" if open => {
            if let Some(href) = tag.attribute("href").and_then(|href| resolve(href, base)) {
                writer.link(href);
            }
        }
        "a" => writer.end_link(),
        "img" => {
            let alt = tag
                .attribute("alt")
                .map(collapse_inline)
                .unwrap_or_default();
            writer.word(&alt);
        }
        "meta" => {
            if let Some(href) = refresh_target(tag).and_then(|href| resolve(href, base)) {
                writer.block("\n\n");
                writer.word("Page redirects to");
                writer.link(href);
                writer.end_link();
                writer.block("\n\n");
            }
        }
        "tr" if open => writer.row(),
        "tr" => writer.end_row(),
        "td" | "th" if open => {
            let span = |name| tag.attribute(name).and_then(|value| value.parse().ok());
            writer.cell(span("colspan"), span("rowspan"));
        }
        "td" | "th" => writer.end_cell(),
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" if open => {
            let level = usize::from(tag.name.as_bytes()[1] - b'0');
            writer.block(&format!("\n\n{} ", "#".repeat(level)));
        }
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => writer.block("\n\n"),
        "ul" if open => writer.list(None),
        "ol" if open => {
            let start = tag.attribute("start").and_then(|start| start.parse().ok());
            writer.list(Some(start.unwrap_or(1)));
        }
        "ul" | "ol" => writer.end_list(),
        "li" if open => writer.item(),
        "blockquote" if open => writer.quote(),
        "blockquote" => writer.end_quote(),
        "hr" => writer.block("\n\n---\n\n"),
        "br" => writer.block("\n"),
        "table" => {
            if !open {
                writer.end_table();
            }
            writer.block("\n\n");
        }
        "p" | "div" | "section" | "article" | "main" => writer.block("\n\n"),
        _ => {}
    }
}

/// The address a `meta` tag of type `refresh` leads to, as in `0; url=/next`.
fn refresh_target(tag: &Tag) -> Option<&str> {
    let equiv = tag.attribute("http-equiv")?;
    if !equiv.eq_ignore_ascii_case("refresh") {
        return None;
    }
    let (_, target) = tag.attribute("content")?.split_once(';')?;
    let (name, value) = target.split_once('=')?;
    let value = value.trim().trim_matches(['"', '\'']);
    name.trim().eq_ignore_ascii_case("url").then_some(value)
}

fn resolve(href: &str, base: Option<&Url>) -> Option<String> {
    let href = fl_base::strings::trim(href);
    if href.is_empty() || href.starts_with('#') {
        return None;
    }
    let url = match base {
        Some(base) => base.join(href),
        None => Url::parse(href),
    };
    match url {
        // Code and embedded data are no address, and data can be larger than the page.
        Ok(url) if matches!(url.scheme(), "javascript" | "data") => None,
        Ok(url) => Some(url.into()),
        Err(_) => Some(href.to_owned()),
    }
}
