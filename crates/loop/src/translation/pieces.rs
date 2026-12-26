//! Finds the prose of a Markdown text by its place in the source.

use std::ops::Range;

use fl_base::strings::is_space;
use fl_base::{Error, Result, utf16};
use markdown::mdast::Node;
use markdown::{ParseOptions, to_mdast};
use unicode_segmentation::UnicodeSegmentation;

use super::html::{decode, visible_text};

/// Longest piece in UTF-16 units.
const MAX_PIECE: usize = 2000;

/// A text for the translator.
pub(super) struct Piece {
    pub range: Range<usize>,
    pub is_html: bool,
}

/// The pieces of `source` in their order.
pub(super) fn find_pieces(source: &str) -> Result<Vec<Piece>> {
    let root = to_mdast(source, &ParseOptions::gfm())
        .map_err(|error| Error::internal(error.to_string()))?;
    let mut finder = Finder {
        source,
        pieces: Vec::new(),
    };
    let place = Place {
        visible: None,
        is_quoted: false,
    };
    finder.walk(root.children().map_or(&[][..], Vec::as_slice), place)?;
    finder.pieces.sort_by_key(|piece| piece.range.start);
    Ok(finder.pieces)
}

struct Finder<'a> {
    source: &'a str,
    pieces: Vec<Piece>,
}

/// Where a node stands.
#[derive(Clone, Copy)]
struct Place<'v> {
    /// The text that inline HTML around the node leaves visible; nothing without HTML.
    visible: Option<&'v [Range<usize>]>,
    /// Lines may begin with the mark of a quote.
    is_quoted: bool,
}

/// Contains text and its formatting, not blocks.
fn is_phrasing(node: &Node) -> bool {
    matches!(
        node,
        Node::Paragraph(_)
            | Node::Heading(_)
            | Node::TableCell(_)
            | Node::Emphasis(_)
            | Node::Strong(_)
            | Node::Delete(_)
            | Node::Link(_)
            | Node::LinkReference(_)
    )
}

/// An address written as it is, whose text is no prose.
fn is_plain_address(node: &Node) -> bool {
    let Node::Link(link) = node else {
        return false;
    };
    let [Node::Text(text)] = &link.children[..] else {
        return false;
    };
    let address = link.url.strip_prefix("mailto:").unwrap_or(&link.url);
    text.value == link.url || text.value == address
}

fn place_of(node: &Node) -> Result<Range<usize>> {
    let place = node
        .position()
        .map(|place| place.start.offset..place.end.offset);
    place.ok_or_else(|| Error::internal("Translation document lost source positions"))
}

impl Finder<'_> {
    fn walk(&mut self, nodes: &[Node], place: Place<'_>) -> Result<()> {
        for node in nodes {
            self.visit(node, place)?;
        }
        Ok(())
    }

    fn visit(&mut self, node: &Node, place: Place<'_>) -> Result<()> {
        let range = place_of(node)?;
        match node {
            Node::Html(_) if place.visible.is_none() => {
                for text in visible_text(&self.source[range.clone()]) {
                    let text = range.start + text.start..range.start + text.end;
                    if place.is_quoted {
                        self.add_lines(text, None, true);
                    } else {
                        self.add(text, true);
                    }
                }
                return Ok(());
            }
            Node::Text(_) => {
                // The parser starts a text behind the backslash of its first escaped sign.
                let is_escaped = self.source[..range.start].ends_with('\\');
                let range = range.start - usize::from(is_escaped)..range.end;
                self.add_lines(range, place.visible, false);
                return Ok(());
            }
            _ if is_plain_address(node) => return Ok(()),
            _ => {}
        }
        let Some(children) = node.children() else {
            return Ok(());
        };
        let place = Place {
            is_quoted: place.is_quoted || matches!(node, Node::Blockquote(_)),
            ..place
        };
        let has_html = children.iter().any(|child| matches!(child, Node::Html(_)));
        if place.visible.is_some() || !has_html || !is_phrasing(node) {
            return self.walk(children, place);
        }
        // The opening and closing tags of inline HTML are nodes of their own, so only the parent
        // shows what is inside them. Code in it is no markup.
        let mut masked = self.source[range.clone()].as_bytes().to_vec();
        mask_code(children, range.start, &mut masked);
        let masked = String::from_utf8_lossy(&masked);
        let visible: Vec<_> = visible_text(&masked)
            .into_iter()
            .map(|text| range.start + text.start..range.start + text.end)
            .collect();
        self.walk(
            children,
            Place {
                visible: Some(&visible),
                ..place
            },
        )
    }

    /// Adds a text line by line, because the marks of quotes and lists stand between the lines.
    fn add_lines(&mut self, range: Range<usize>, visible: Option<&[Range<usize>]>, is_html: bool) {
        let mut start = range.start;
        for (index, line) in self.source[range].split_inclusive('\n').enumerate() {
            let end = start + line.len();
            let mark = line.trim_start_matches([' ', '\t', '>']);
            let from = if index == 0 { start } else { end - mark.len() };
            match visible {
                Some(visible) => {
                    for part in visible {
                        self.add(from.max(part.start)..end.min(part.end), true);
                    }
                }
                None => self.add(from..end, is_html),
            }
            start = end;
        }
    }

    fn add(&mut self, range: Range<usize>, is_html: bool) {
        if range.start >= range.end {
            return;
        }
        let raw = &self.source[range.clone()];
        let text = raw.trim_start_matches(is_space);
        let start = range.start + raw.len() - text.len();
        let text = text.trim_end_matches(is_space);
        let has_words = if is_html {
            decode(text).contains(char::is_alphanumeric)
        } else {
            text.contains(char::is_alphanumeric)
        };
        if !has_words {
            return;
        }
        let mut push = |range: Range<usize>| {
            self.pieces.push(Piece {
                range: start + range.start..start + range.end,
                is_html,
            });
        };
        let (mut from, mut size) = (0, 0);
        for (at, word) in text.split_word_bound_indices() {
            let length = utf16::len(word);
            if size > 0 && size + length > MAX_PIECE {
                push(from..at);
                (from, size) = (at, 0);
            }
            if length <= MAX_PIECE {
                size += length;
                continue;
            }
            for (inside, char) in word.char_indices() {
                if size + char.len_utf16() > MAX_PIECE {
                    push(from..at + inside);
                    (from, size) = (at + inside, 0);
                }
                size += char.len_utf16();
            }
        }
        push(from..text.len());
    }
}

/// Overwrites inline code with spaces of the same length.
fn mask_code(nodes: &[Node], start: usize, text: &mut [u8]) {
    for node in nodes {
        if let (Node::InlineCode(_), Some(place)) = (node, node.position()) {
            text[place.start.offset - start..place.end.offset - start].fill(b' ');
        } else if let Some(children) = node.children() {
            mask_code(children, start, text);
        }
    }
}
