//! A document as text and tags, read by the HTML5 tokenizer, and white space.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{
    BufferQueue, Token as Lexed, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};

pub(crate) fn is_space(char: char) -> bool {
    matches!(char, ' ' | '\t' | '\n' | '\r' | '\x0c')
}

/// Runs of white space as one space, none at the ends.
pub(crate) fn collapse_inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split(is_space).filter(|word| !word.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// A non-breaking space is written as a plain one.
fn plain_spaces(text: &str) -> String {
    text.replace('\u{a0}', " ")
}

pub(crate) struct Tag {
    pub name: String,
    pub closing: bool,
    pub self_closing: bool,
    /// Where the end tag of a start tag is among the tokens; nothing when it has none.
    pub end: Option<usize>,
    attributes: Vec<(String, String)>,
}

impl Tag {
    /// The value of the attribute, with entities decoded.
    pub(crate) fn attribute(&self, wanted: &str) -> Option<&str> {
        let found = self.attributes.iter().find(|(name, _)| name == wanted);
        found.map(|(_, value)| value.as_str())
    }
}

pub(crate) enum Token {
    Text(String),
    Tag(Tag),
}

#[derive(Default)]
struct Sink {
    tokens: RefCell<Vec<Token>>,
    text: Cell<StrTendril>,
}

impl Sink {
    fn flush(&self) {
        let text = self.text.take();
        if !text.is_empty() {
            let token = Token::Text(plain_spaces(&text));
            self.tokens.borrow_mut().push(token);
        }
    }
}

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Lexed, _line: u64) -> TokenSinkResult<()> {
        match token {
            Lexed::CharacterTokens(more) => {
                let mut text = self.text.take();
                text.push_tendril(&more);
                self.text.set(text);
            }
            Lexed::TagToken(tag) => {
                self.flush();
                let closing = tag.kind == html5ever::tokenizer::EndTag;
                let name = tag.name.to_string();
                // Without a tree builder, the sink says where `<` stops opening a tag.
                let raw = match name.as_str() {
                    _ if closing || tag.self_closing => None,
                    "script" => Some(RawKind::ScriptData),
                    "style" | "xmp" | "iframe" | "noembed" | "noframes" => Some(RawKind::Rawtext),
                    "title" | "textarea" => Some(RawKind::Rcdata),
                    _ => None,
                };
                let attributes = tag.attrs.iter().map(|attribute| {
                    let name = attribute.name.local.to_string();
                    (name, plain_spaces(&attribute.value))
                });
                self.tokens.borrow_mut().push(Token::Tag(Tag {
                    name,
                    closing,
                    self_closing: tag.self_closing,
                    end: None,
                    attributes: attributes.collect(),
                }));
                if let Some(raw) = raw {
                    return TokenSinkResult::RawData(raw);
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

/// Comments and declarations are left out.
pub(crate) fn tokens(html: &str) -> Vec<Token> {
    let tokenizer = Tokenizer::new(Sink::default(), TokenizerOpts::default());
    let input = BufferQueue::default();
    input.push_back(StrTendril::from(html));
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    tokenizer.sink.flush();
    let mut tokens = tokenizer.sink.tokens.take();
    pair(&mut tokens);
    tokens
}

/// Gives every start tag the place of its end tag, in one pass.
fn pair(tokens: &mut [Token]) {
    let mut open: HashMap<String, Vec<usize>> = HashMap::new();
    let mut pairs = Vec::new();
    for (at, token) in tokens.iter().enumerate() {
        match token {
            Token::Tag(tag) if tag.closing => {
                let start = open.get_mut(&tag.name).and_then(Vec::pop);
                pairs.extend(start.map(|start| (start, at)));
            }
            Token::Tag(tag) if !tag.self_closing => {
                open.entry(tag.name.clone()).or_default().push(at);
            }
            _ => {}
        }
    }
    for (start, end) in pairs {
        if let Token::Tag(tag) = &mut tokens[start] {
            tag.end = Some(end);
        }
    }
}
