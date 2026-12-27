//! What a page points at: `[[names]]` and Markdown links.

use std::ops::Range;

use indexmap::IndexSet;
use markdown::mdast::Node;
use markdown::{ParseOptions, to_mdast};

/// Where `body` shows code: a link there is an example, not a link.
fn code_ranges(body: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut nodes = blocks(body);
    while let Some(node) = nodes.pop() {
        if matches!(node, Node::Code(_) | Node::InlineCode(_))
            && let Some(at) = node.position()
        {
            ranges.push(at.start.offset..at.end.offset);
        }
        if let Some(children) = node.children() {
            nodes.extend(children.iter().cloned());
        }
    }
    ranges
}

/// The places of the text inside `[[..]]`, in order, outside code.
pub(crate) fn wiki_spans(text: &str) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    if !text.contains("[[") {
        return spans;
    }
    let code = code_ranges(text);
    let mut at = 0;
    while let Some(open) = text[at..].find("[[") {
        let start = at + open + 2;
        if code.iter().any(|range| range.contains(&(start - 2))) {
            at = start - 1;
            continue;
        }
        let Some(len) = text[start..].find("]]") else {
            break;
        };
        spans.push(start..start + len);
        at = start + len + 2;
    }
    spans
}

/// The text inside every `[[..]]`, in order.
pub fn wiki_links(text: &str) -> Vec<&str> {
    let spans = wiki_spans(text).into_iter();
    spans.map(|span| &text[span]).collect()
}

/// What the inside of `[[..]]` may name, each a start of it: a title can hold `|` or `#` itself, so
/// the whole goes first, then without `|label`, then without `#section`.
pub(crate) fn wiki_names(inside: &str) -> [&str; 3] {
    let named = inside.split('|').next().unwrap_or(inside);
    // In a table the bar is written `\|`.
    let named = named.trim_end_matches('\\');
    [inside, named, named.split('#').next().unwrap_or(named)]
}

/// The addresses of links and images as `body` writes them, with their places.
pub(crate) fn url_spans(body: &str) -> Vec<(Range<usize>, &str)> {
    let mut spans = Vec::new();
    let mut nodes = blocks(body);
    while let Some(node) = nodes.pop() {
        if let Some(children) = node.children() {
            nodes.extend(children.iter().cloned());
        }
        let (url, opens) = match &node {
            Node::Link(link) => (&link.url, "]("),
            Node::Image(image) => (&image.url, "]("),
            Node::Definition(definition) => (&definition.url, "]:"),
            _ => continue,
        };
        let Some(at) = node.position() else { continue };
        let whole = &body[at.start.offset..at.end.offset];
        let Some(open) = whole.rfind(opens) else {
            continue;
        };
        // An address written with escapes or entities is not found and stays as it is.
        let Some(found) = whole[open..].find(url.as_str()).filter(|_| !url.is_empty()) else {
            continue;
        };
        let start = at.start.offset + open + found;
        spans.push((start..start + url.len(), &body[start..start + url.len()]));
    }
    spans
}

/// `text` with the named places replaced; the places do not overlap.
pub(crate) fn splice(text: &str, mut edits: Vec<(Range<usize>, String)>) -> String {
    edits.sort_by_key(|(range, _)| range.start);
    let mut out = text.to_owned();
    for (range, next) in edits.into_iter().rev() {
        out.replace_range(range, &next);
    }
    out
}

/// The address of `to` as seen from `folder`, both relative to the space.
pub(crate) fn relative(folder: &str, to: &str) -> String {
    let from: Vec<_> = folder.split('/').filter(|part| !part.is_empty()).collect();
    let to: Vec<_> = to.split('/').collect();
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut parts = vec![".."; from.len() - shared];
    parts.extend(&to[shared..]);
    parts.join("/")
}

#[derive(Debug, Clone, Default)]
pub(crate) struct PageLinks {
    pub paths: IndexSet<String>,
    pub wiki: IndexSet<String>,
}

pub(crate) fn blocks(body: &str) -> Vec<Node> {
    match to_mdast(body, &ParseOptions::default()) {
        Ok(Node::Root(root)) => root.children,
        // Only MDX, which is off, can fail to parse.
        _ => Vec::new(),
    }
}

/// `decodeURIComponent`: nothing when an escape or the decoded text is malformed.
pub(crate) fn decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let high = char::from(rest.next()?).to_digit(16)?;
        let low = char::from(rest.next()?).to_digit(16)?;
        bytes.push((high * 16 + low) as u8);
    }
    String::from_utf8(bytes).ok()
}

pub(crate) fn normalize(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => drop(parts.pop()),
            ".." if absolute => {}
            part => parts.push(part),
        }
    }
    let mut out = parts.join("/");
    if out.is_empty() && !absolute {
        out.push('.');
    }
    if path.ends_with('/') && !out.is_empty() {
        out.push('/');
    }
    if absolute { format!("/{out}") } else { out }
}

pub(crate) fn page_links(path: &str, body: &str) -> PageLinks {
    let folder = path.rsplit_once('/').map_or(".", |(folder, _)| folder);
    let mut paths = IndexSet::new();
    let mut nodes = blocks(body);
    while let Some(node) = nodes.pop() {
        if let Some(children) = node.children() {
            nodes.extend(children.iter().cloned());
        }
        let url = match &node {
            Node::Link(link) => &link.url,
            Node::Definition(definition) => &definition.url,
            _ => continue,
        };
        let target = url.split('#').next().unwrap_or_default();
        if target.is_empty() {
            continue;
        }
        // A literal percent sign can be part of a filename.
        let decoded = decode(target).unwrap_or_else(|| target.to_owned());
        paths.insert(normalize(&decoded));
        paths.insert(normalize(&format!("{folder}/{decoded}")));
    }
    let wiki = wiki_links(body).into_iter().map(str::to_owned).collect();
    PageLinks { paths, wiki }
}
