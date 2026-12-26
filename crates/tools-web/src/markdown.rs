//! HTML as Markdown, without navigation and footers.

mod writer;

use url::Url;

use crate::html::{Scanner, Tag, Token, collapse_inline, decode_entities};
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
    let base = base_url.and_then(|url| Url::parse(url).ok());
    let mut scanner = Scanner::new(html);
    let mut writer = Writer::default();
    let mut title = String::new();
    while let Some(token) = scanner.next() {
        let tag = match token {
            Token::Text(raw) => {
                writer.text(&decode_entities(raw));
                continue;
            }
            Token::Tag(tag) => tag,
        };
        let name = tag.name.as_str();
        if !tag.closing && !tag.self_closing && DROPPED.contains(&name) {
            scanner.take_element(name);
        } else if !tag.closing && name == "title" {
            title = collapse_inline(&decode_entities(scanner.take_element("title")));
        } else {
            element(&mut writer, &tag, base.as_ref());
        }
    }
    Page {
        title,
        markdown: writer.finish(),
    }
}

fn element(writer: &mut Writer, tag: &Tag, base: Option<&Url>) {
    let open = !tag.closing;
    match tag.name.as_str() {
        "pre" => writer.pre(open),
        "code" => writer.code(open),
        "a" if open => {
            if let Some(href) = tag.attribute("href").and_then(|href| resolve(&href, base)) {
                writer.link(href);
            }
        }
        "a" => writer.end_link(),
        "tr" if open => writer.row(),
        "tr" => writer.end_row(),
        "td" | "th" if open => writer.cell(),
        "td" | "th" => writer.end_cell(),
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" if open => {
            let level = usize::from(tag.name.as_bytes()[1] - b'0');
            writer.block(&format!("\n\n{} ", "#".repeat(level)));
        }
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => writer.block("\n\n"),
        "li" => writer.block(if open { "\n- " } else { "\n" }),
        "blockquote" => writer.block(if open { "\n\n> " } else { "\n\n" }),
        "hr" => writer.block("\n\n---\n\n"),
        "br" => writer.block("\n"),
        "table" => {
            if !open {
                writer.end_row();
            }
            writer.block("\n\n");
        }
        "p" | "div" | "section" | "article" | "main" | "ul" | "ol" => writer.block("\n\n"),
        _ => {}
    }
}

fn resolve(href: &str, base: Option<&Url>) -> Option<String> {
    let href = fl_base::strings::trim(href);
    let script = href
        .get(..11)
        .is_some_and(|head| head.eq_ignore_ascii_case("javascript:"));
    if href.is_empty() || href.starts_with('#') || script {
        return None;
    }
    let url = match base {
        Some(base) => base.join(href),
        None => Url::parse(href),
    };
    Some(url.map_or_else(|_| href.to_owned(), String::from))
}
