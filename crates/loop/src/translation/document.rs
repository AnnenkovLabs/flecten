//! Splits a Markdown text into the pieces a translator may change.
//!
//! The pieces are places in the source, so code and markup are never written anew: everything
//! between them comes back byte for byte.

use std::borrow::Cow;
use std::ops::Range;

use fl_base::error::codes;
use fl_base::{Error, Result};

use super::html::{decode, escape};
use super::pieces::{Piece, find_pieces};

pub(super) struct TranslationDocument<'a> {
    source: &'a str,
    pieces: Vec<Piece>,
    /// What the translator gets, in the order of the source.
    pub texts: Vec<Cow<'a, str>>,
}

impl<'a> TranslationDocument<'a> {
    pub fn new(source: &'a str) -> Result<Self> {
        let pieces = find_pieces(source)?;
        let texts = pieces
            .iter()
            .map(|piece| {
                let raw = &source[piece.range.clone()];
                if piece.is_html {
                    decode(raw).into()
                } else {
                    raw.into()
                }
            })
            .collect();
        Ok(Self {
            source,
            pieces,
            texts,
        })
    }

    /// The source with the translated pieces in their places.
    pub fn restore(&self, translated: &[String]) -> Result<String> {
        if translated.len() != self.pieces.len() {
            return Err(Error::new(
                codes::PROVIDER_FAILED,
                "Translation segment count mismatch",
            ));
        }
        let mut result = String::with_capacity(self.source.len());
        let mut cursor = 0;
        for ((piece, original), text) in self.pieces.iter().zip(&self.texts).zip(translated) {
            let Range { start, end } = piece.range;
            result.push_str(&self.source[cursor..start]);
            if text == original {
                result.push_str(&self.source[start..end]);
            } else if piece.is_html {
                result.push_str(&escape(text));
            } else {
                result.push_str(text);
            }
            cursor = end;
        }
        result.push_str(&self.source[cursor..]);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(source: &str) -> TranslationDocument<'_> {
        let document = TranslationDocument::new(source).unwrap();
        let same: Vec<String> = document.texts.iter().map(|text| text.to_string()).collect();
        assert_eq!(document.restore(&same).unwrap(), source);
        document
    }

    fn with_all(source: &str, text: &str) -> String {
        let document = document(source);
        document
            .restore(&vec![text.to_owned(); document.texts.len()])
            .unwrap()
    }

    #[test]
    fn code_links_and_html_keep_their_bytes() {
        let source = "# Heading\n\nRead `src/кошик.ts` and [docs](https://example.com/ru).\n\n```js\nconst title = \"Не менять\";\n```\n\n<summary><p title=\"keep\">Ready &amp; safe.</p><style>p{color:red}</style><script>const n=\"Ready\"</script><pre>literal</pre><span translate=\"no\">Acme</span></summary>";
        let document = document(source);
        assert_eq!(
            document.texts,
            ["Heading", "Read", "and", "docs", "Ready & safe."]
        );
        let translated = [
            "Heading",
            "Read",
            "and",
            "docs",
            "Готово <script>bad()</script> & безопасно.",
        ];
        let result = document.restore(&translated.map(str::to_owned)).unwrap();
        assert!(result.contains(
            "<p title=\"keep\">Готово &lt;script&gt;bad()&lt;/script&gt; &amp; безопасно.</p>"
        ));
        assert!(result.contains("<script>const n=\"Ready\"</script>"));
        assert!(result.contains("<span translate=\"no\">Acme</span>"));
        assert!(document.restore(&[]).is_err());
    }

    #[test]
    fn nested_blocks_and_inline_html_keep_their_marks() {
        let source = "> First line\n> second line\n>\n> - **Read** `src/кошик.ts`\n>   continuation\n\n| Name | Value |\n| --- | --- |\n| Ready | `literal` |\n\nVisit <https://example.com/path> or <a href=\"/ru\">**docs** `const x=\"<code>\"`</a> and <code>keep</code> text.";
        let output = with_all(source, "Перевод");
        assert!(output.contains("> Перевод\n> Перевод"));
        assert!(output.contains("**Перевод** `src/кошик.ts`\n>   Перевод"));
        assert!(output.contains("| Перевод | `literal` |"));
        assert!(output.contains("<https://example.com/path>"));
        assert!(output.contains("<a href=\"/ru\">**Перевод** `const x=\"<code>\"`</a>"));
        assert!(output.contains("<code>keep</code> Перевод"));
    }

    #[test]
    fn html_blocks_in_lists_and_quotes_are_translated() {
        assert_eq!(
            with_all("- <div>\n  Text\n  </div>", "X"),
            "- <div>\n  X\n  </div>"
        );
        assert_eq!(
            with_all("> <div>\n> Text\n> </div>", "X"),
            "> <div>\n> X\n> </div>"
        );
    }

    #[test]
    fn untranslated_html_covers_formatting_inside_it() {
        let source = "Say <span translate=\"no\">**bold <i>x</i>**</span> now";
        assert_eq!(document(source).texts, ["Say", "now"]);
    }

    #[test]
    fn addresses_and_signs_are_no_prose() {
        let document =
            document("Write to foo@example.com or https://example.com now.\n\n---\n\n- 1\\. ***");
        assert!(
            document
                .texts
                .iter()
                .all(|text| !text.contains("example.com"))
        );
        assert_eq!(TranslationDocument::new("!!! ???").unwrap().texts.len(), 0);
    }

    #[test]
    fn an_escaped_sign_keeps_its_backslash() {
        assert_eq!(document("\\[ sum \\] here").texts, ["\\[ sum \\] here"]);
        assert_eq!(document("`a\\`\\*b").texts, ["\\*b"]);
    }

    #[test]
    fn long_text_is_split_between_words() {
        let source = "word ".repeat(1000);
        let texts = document(&source).texts;
        assert_eq!(texts.len(), 3);
        assert!(texts.iter().all(|text| text.len() <= 2000));
        assert_eq!(document(&"я".repeat(4500)).texts.len(), 3);
    }
}
