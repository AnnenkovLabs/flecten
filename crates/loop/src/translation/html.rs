//! Finds the text a reader sees in HTML, by its place in the source.

use std::cell::RefCell;
use std::ops::Range;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::{RawKind, State};
use html5ever::tokenizer::{
    BufferQueue, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};

use super::html_tag::{read_tag, skip_markup};

/// Elements whose content is code or a picture, or is not shown as text.
const OPAQUE: [&str; 13] = [
    "script",
    "style",
    "code",
    "pre",
    "svg",
    "math",
    "textarea",
    "template",
    "iframe",
    "noembed",
    "noframes",
    "xmp",
    "plaintext",
];
/// Elements whose content ends only with their own end tag, whatever else is written there.
const RAW: [&str; 8] = [
    "script", "style", "textarea", "title", "iframe", "noembed", "noframes", "xmp",
];
const VOID: [&str; 14] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];
/// Elements that end an open paragraph.
const BLOCKS: [&str; 34] = [
    "address",
    "article",
    "aside",
    "blockquote",
    "center",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hgroup",
    "hr",
    "main",
    "menu",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "ul",
];

/// Whether the start of `next` ends an open `element` that has no end tag.
fn ends(next: &str, element: &str) -> bool {
    match next {
        "li" => element == "li",
        "dt" | "dd" => matches!(element, "dt" | "dd"),
        "option" => element == "option",
        "optgroup" => matches!(element, "option" | "optgroup"),
        "td" | "th" => matches!(element, "td" | "th"),
        "tr" => matches!(element, "td" | "th" | "tr"),
        "thead" | "tbody" | "tfoot" => {
            matches!(element, "td" | "th" | "tr" | "thead" | "tbody" | "tfoot")
        }
        next => element == "p" && BLOCKS.contains(&next),
    }
}

struct Element {
    name: String,
    is_opaque: bool,
}

/// The end of the content of a raw element: the place of its end tag.
fn raw_end(source: &str, from: usize, name: &str) -> usize {
    let mut at = from;
    while let Some(found) = source[at..].find("</") {
        let start = at + found;
        at = start + 2;
        let after = at + name.len();
        let is_own = source
            .get(at..after)
            .is_some_and(|text| text.eq_ignore_ascii_case(name));
        let closes = |byte: &u8| byte.is_ascii_whitespace() || matches!(byte, b'/' | b'>');
        if is_own && source.as_bytes().get(after).is_some_and(closes) {
            return start;
        }
    }
    source.len()
}

/// The ranges of visible text that may be translated, in order.
pub(super) fn visible_text(source: &str) -> Vec<Range<usize>> {
    let bytes = source.as_bytes();
    let mut texts = Vec::new();
    let mut open: Vec<Element> = Vec::new();
    // `text` is where the current text began, `at` where the next `<` is looked for.
    let (mut text, mut at) = (0, 0);
    let mut keep = |range: Range<usize>, open: &[Element]| {
        if !range.is_empty() && !open.iter().any(|element| element.is_opaque) {
            texts.push(range);
        }
    };
    while let Some(found) = source[at..].find('<') {
        let start = at + found;
        let next = bytes.get(start + 1).copied().unwrap_or_default();
        let is_end = next == b'/';
        let name = start + 1 + usize::from(is_end);
        let is_tag = bytes.get(name).is_some_and(u8::is_ascii_alphabetic);
        if !is_tag && !matches!(next, b'/' | b'!' | b'?') {
            at = start + 1;
            continue;
        }
        keep(text..start, &open);
        if !is_tag {
            at = skip_markup(source, start);
            text = at;
            continue;
        }
        let Some(tag) = read_tag(source, name) else {
            // An unfinished tag takes the rest of the source with it.
            return texts;
        };
        at = tag.end;
        text = at;
        if is_end {
            if let Some(index) = open.iter().rposition(|element| element.name == tag.name) {
                open.truncate(index);
            }
            continue;
        }
        let is_foreign = open
            .iter()
            .any(|element| matches!(&*element.name, "svg" | "math"));
        while !is_foreign && open.last().is_some_and(|last| ends(&tag.name, &last.name)) {
            open.pop();
        }
        let is_drawing = is_foreign || matches!(&*tag.name, "svg" | "math");
        if VOID.contains(&&*tag.name) || (is_drawing && tag.is_closed) {
            continue;
        }
        let is_raw = !is_foreign && RAW.contains(&&*tag.name);
        open.push(Element {
            is_opaque: tag.is_untranslated || OPAQUE.contains(&&*tag.name),
            name: tag.name,
        });
        if is_raw {
            let end = raw_end(source, at, &open[open.len() - 1].name);
            keep(at..end, &open);
            at = end;
            text = at;
        }
    }
    keep(text..source.len(), &open);
    texts
}

#[derive(Default)]
struct Characters(RefCell<String>);

impl TokenSink for Characters {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        if let Token::CharacterTokens(text) = token {
            self.0.borrow_mut().push_str(&text);
        }
        TokenSinkResult::Continue
    }
}

/// Text of HTML with its character references resolved.
pub(super) fn decode(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let options = TokenizerOpts {
        // Text between tags: a `<` in it is a character.
        initial_state: Some(State::RawData(RawKind::Rcdata)),
        discard_bom: false,
        ..TokenizerOpts::default()
    };
    let tokenizer = Tokenizer::new(Characters::default(), options);
    let input = BufferQueue::default();
    input.push_back(StrTendril::from(text));
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    tokenizer.sink.0.into_inner()
}

/// Text as it has to stand between tags.
pub(super) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(source: &str) -> Vec<&str> {
        let ranges = visible_text(source).into_iter();
        ranges.map(|range| &source[range]).collect()
    }

    #[test]
    fn code_and_untranslated_elements_are_left_out() {
        assert_eq!(
            texts(
                "a <b title=\"x > y\">b</b><!-- c --><script>if (a</b) {}</script>\
                 <span class='x notranslate'>d<i>e</i></span> f<pre>g</pre>"
            ),
            ["a ", "b", " f"]
        );
        assert_eq!(
            texts("<title>a <b> &amp; c</title>d"),
            ["a <b> &amp; c", "d"]
        );
        assert_eq!(texts("<svg><path/><text>x</text></svg>y"), ["y"]);
    }

    #[test]
    fn elements_without_end_tags_end_where_browsers_end_them() {
        assert_eq!(texts("<li translate=no>Acme<li>Beta"), ["Beta"]);
        assert_eq!(texts("<p translate=no>Acme<br>x<p>Beta"), ["Beta"]);
        assert_eq!(texts("<img translate=no>Beta</x> c"), ["Beta", " c"]);
    }

    #[test]
    fn a_plain_less_than_sign_is_text_and_a_cut_tag_is_not() {
        assert_eq!(texts("1 < 2 <3"), ["1 < 2 <3"]);
        assert_eq!(texts("a <b title=\"x"), ["a "]);
        assert_eq!(texts("a <!-- b"), ["a "]);
    }

    #[test]
    fn references_are_resolved_once() {
        assert_eq!(
            decode("a &amp;lt; b &lt; c &copy; &nope; &"),
            "a &lt; b < c © &nope; &"
        );
        assert_eq!(escape("<a> & b"), "&lt;a&gt; &amp; b");
    }
}
