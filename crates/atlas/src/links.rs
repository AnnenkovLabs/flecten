//! What a page points at: `[[names]]` and Markdown links.

use indexmap::IndexSet;
use markdown::mdast::Node;
use markdown::{ParseOptions, to_mdast};

/// The names inside `[[..]]`, in order.
pub fn wiki_links(text: &str) -> Vec<&str> {
    let mut links = Vec::new();
    let mut rest = text;
    while let Some((_, after)) = rest.split_once("[[") {
        let Some((name, next)) = after.split_once("]]") else {
            break;
        };
        links.push(name);
        rest = next;
    }
    links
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
fn decode(text: &str) -> Option<String> {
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

fn normalize(path: &str) -> String {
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
