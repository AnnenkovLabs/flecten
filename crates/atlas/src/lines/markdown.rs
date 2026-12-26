//! A message without its Markdown marks, for pushes and plugin channels.

use markdown::mdast::Node;
use markdown::{ParseOptions, to_mdast};

fn span(node: &Node) -> Option<(usize, usize)> {
    node.position().map(|at| (at.start.offset, at.end.offset))
}

struct Plain<'a> {
    source: &'a str,
    out: String,
}

impl Plain<'_> {
    /// Blank lines between two blocks are kept as they were.
    fn blocks(&mut self, nodes: &[Node], tight: bool) {
        let mut end: Option<usize> = None;
        for node in nodes {
            let at = span(node);
            if let (Some(end), Some((start, _))) = (end, at) {
                let breaks = self
                    .source
                    .get(end..start)
                    .map_or(0, |gap| gap.matches('\n').count());
                if breaks >= 2 {
                    (0..breaks).for_each(|_| self.out.push('\n'));
                }
            }
            // A list's span can take in the blank line after it.
            end = at.map(|(_, end)| self.source.get(..end).map_or(end, |to| to.trim_end().len()));
            self.node(node, tight);
        }
    }

    fn inline(&mut self, nodes: &[Node]) {
        nodes.iter().for_each(|node| self.node(node, false));
    }

    fn slice(&mut self, node: &Node) {
        let text = span(node).and_then(|(start, end)| self.source.get(start..end));
        self.out.push_str(text.unwrap_or_default());
    }

    fn node(&mut self, node: &Node, tight: bool) {
        match node {
            Node::InlineCode(code) => self.out.push_str(&code.value),
            Node::Code(code) => {
                self.out.push_str(&code.value);
                self.out.push('\n');
            }
            Node::Text(text) => self.out.push_str(&text.value),
            Node::Break(_) => self.out.push('\n'),
            Node::Image(image) => self.out.push_str(&image.alt),
            Node::Html(html) => self.out.push_str(&html.value),
            Node::Paragraph(paragraph) => {
                self.inline(&paragraph.children);
                if !tight {
                    self.out.push('\n');
                }
            }
            Node::Heading(heading) => {
                self.inline(&heading.children);
                self.out.push('\n');
            }
            Node::List(list) => {
                let spread = list.spread
                    || list
                        .children
                        .iter()
                        .any(|item| matches!(item, Node::ListItem(item) if item.spread));
                for item in &list.children {
                    let Node::ListItem(item) = item else { continue };
                    if let Some(checked) = item.checked {
                        self.out.push_str(if checked { "[x] " } else { "[ ] " });
                    }
                    self.blocks(&item.children, !spread);
                    self.out.push('\n');
                }
            }
            Node::Blockquote(quote) => self.blocks(&quote.children, false),
            Node::Table(_) | Node::ThematicBreak(_) | Node::Definition(_) => self.slice(node),
            other => match other.children() {
                Some(children) => self.inline(children),
                None => self.slice(other),
            },
        }
    }
}

/// The text a person would read, without marks.
pub fn plain_text(text: &str) -> String {
    let Ok(Node::Root(root)) = to_mdast(text, &ParseOptions::gfm()) else {
        return text.trim().to_owned();
    };
    let mut plain = Plain {
        source: text,
        out: String::new(),
    };
    plain.blocks(&root.children, false);
    plain.out.trim().to_owned()
}
