//! The first words a page says, without markup.

use fl_base::utf16;
use markdown::mdast::Node;

use crate::links::blocks;

const EXCERPT: usize = 180;

/// Headings, code and tables are left out.
pub(crate) fn page_excerpt(body: &str) -> String {
    let mut words = String::new();
    let mut length = 0;
    // List items follow each other on one line, so a dot keeps them apart.
    let (mut item, mut listed) = (false, false);
    let mut nodes = blocks(body);
    nodes.reverse();
    while length < EXCERPT {
        let Some(node) = nodes.pop() else { break };
        if matches!(node, Node::Heading(_)) {
            continue;
        }
        if let Some(children) = node.children() {
            nodes.extend(children.iter().rev().cloned());
        }
        let value = match &node {
            Node::ListItem(_) => {
                item = true;
                continue;
            }
            Node::Paragraph(_) => {
                if !words.is_empty() {
                    words.push_str(if item && listed { " · " } else { " " });
                }
                listed = item;
                item = false;
                continue;
            }
            Node::Text(text) => &text.value,
            Node::InlineCode(code) => &code.value,
            _ => continue,
        };
        // Without the table extension a table is a paragraph that starts with a bar.
        if value.starts_with('|') {
            continue;
        }
        let text = value
            .replacen("[ ] ", "", 1)
            .replacen("[x] ", "", 1)
            .replace("[[", "")
            .replace("]]", "")
            .replace('\n', " ");
        length += utf16::len(&text);
        words.push_str(&text);
    }
    let text = words.trim();
    if utf16::len(text) > EXCERPT {
        format!("{}…", utf16::head(text, EXCERPT).trim_end())
    } else {
        text.to_owned()
    }
}
