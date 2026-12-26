//! How much of a text that still grows can be translated already.

use markdown::mdast::Node;
use markdown::{ParseOptions, to_mdast};
use unicode_segmentation::UnicodeSegmentation;

/// Marks that can begin something whose end has not come yet.
const OPENING: [char; 6] = ['*', '_', '~', '`', '[', '<'];

fn has_blank_line(text: &str) -> bool {
    text.split('\n').skip(1).any(|line| line.trim().is_empty()) && text.matches('\n').count() > 1
}

/// The bytes that later text cannot change. The last block is held back, because what follows can
/// still give it another meaning; of a paragraph of plain words the last sentence is.
pub(super) fn stable_prefix(text: &str) -> usize {
    let Ok(Node::Root(root)) = to_mdast(text, &ParseOptions::gfm()) else {
        return 0;
    };
    let Some((last, position)) = root
        .children
        .last()
        .and_then(|last| Some((last, last.position()?)))
    else {
        return 0;
    };
    let (start, end) = (position.start.offset, position.end.offset);
    if has_blank_line(&text[end..]) {
        return end;
    }
    let Node::Paragraph(paragraph) = last else {
        return start;
    };
    if !paragraph
        .children
        .iter()
        .all(|child| matches!(child, Node::Text(_)))
    {
        return start;
    }
    let sentences = text[start..end].split_sentence_bound_indices();
    let is_whole = |at: &usize| !text[start..start + at].contains(OPENING);
    start
        + sentences
            .map(|(at, _)| at)
            .filter(is_whole)
            .last()
            .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::stable_prefix;

    #[test]
    fn whole_sentences_are_ready_and_open_marks_are_not() {
        assert_eq!(
            stable_prefix("First sentence. Second sentence still coming"),
            16
        );
        assert_eq!(stable_prefix("Heading\n\nFirst. Second"), 16);
        assert_eq!(stable_prefix("One. **Two. Three"), 5);
        assert_eq!(stable_prefix("```ts\nconst x = 1;"), 0);
        assert_eq!(stable_prefix("```ts\nconst x = 1;\n\nlet y"), 0);
        assert_eq!(stable_prefix("```ts\nconst x = 1;\n\n\n"), 0);
        assert_eq!(
            stable_prefix("<summary><p>First sentence. Second sentence"),
            0
        );
        assert_eq!(stable_prefix("Use `a. b` and. More"), 0);
        assert_eq!(stable_prefix("- one\n- two"), 0);
        assert_eq!(stable_prefix("Done.\n\n"), 5);
        assert_eq!(stable_prefix(""), 0);
    }
}
