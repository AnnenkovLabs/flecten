//! The pieces of HTML both extractors read: tags, attributes, entities and white space.

use fl_base::strings::trim;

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

fn decode_entity(name: &str) -> Option<char> {
    let named = [
        ("amp", '&'),
        ("lt", '<'),
        ("gt", '>'),
        ("quot", '"'),
        ("apos", '\''),
        ("nbsp", ' '),
    ];
    if let Some((_, char)) = named.iter().find(|(key, _)| name.eq_ignore_ascii_case(key)) {
        return Some(*char);
    }
    let body = name.strip_prefix('#')?;
    let (digits, radix) = match body.strip_prefix(['x', 'X']) {
        Some(digits) => (digits, 16),
        None => (body, 10),
    };
    if digits.is_empty() {
        return None;
    }
    let mut code: u32 = 0;
    for digit in digits.chars() {
        code = code
            .saturating_mul(radix)
            .saturating_add(digit.to_digit(radix)?);
    }
    let char = char::from_u32(code).filter(|_| code != 0);
    Some(char.unwrap_or(char::REPLACEMENT_CHARACTER))
}

pub(crate) fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp + 1..];
        let decoded = rest
            .bytes()
            .take(12)
            .position(|byte| byte == b';')
            .and_then(|end| Some((decode_entity(&rest[..end])?, end)));
        match decoded {
            Some((char, end)) => {
                out.push(char);
                rest = &rest[end + 1..];
            }
            None => out.push('&'),
        }
    }
    out.push_str(rest);
    out
}

pub(crate) struct Tag {
    pub name: String,
    pub closing: bool,
    pub self_closing: bool,
    attributes: String,
}

impl Tag {
    /// The last value of the attribute, with entities decoded.
    pub(crate) fn attribute(&self, wanted: &str) -> Option<String> {
        let mut found = None;
        let mut rest = self.attributes.as_str();
        loop {
            rest = rest.trim_start_matches(is_space);
            if rest.is_empty() {
                return found;
            }
            let end = rest.find(|c| is_space(c) || c == '=').unwrap_or(rest.len());
            let name = &rest[..end];
            rest = rest[end..].trim_start_matches(is_space);
            let mut value = "";
            if let Some(after) = rest.strip_prefix('=') {
                let after = after.trim_start_matches(is_space);
                if let Some(quote) = after.chars().next().filter(|c| matches!(c, '"' | '\'')) {
                    let body = &after[1..];
                    let close = body.find(quote).unwrap_or(body.len());
                    value = &body[..close];
                    rest = body.get(close + 1..).unwrap_or("");
                } else {
                    let close = after.find(is_space).unwrap_or(after.len());
                    value = &after[..close];
                    rest = &after[close..];
                }
            }
            if name.eq_ignore_ascii_case(wanted) {
                found = Some(decode_entities(value));
            }
        }
    }
}

fn parse_tag(source: &str) -> Option<Tag> {
    let mut text = trim(source);
    if text.starts_with(['!', '?']) {
        return None;
    }
    let closing = text.starts_with('/');
    if closing {
        text = text[1..].trim_start();
    }
    let self_closing = text.ends_with('/');
    if self_closing {
        text = &text[..text.len() - 1];
    }
    let end = text.find(is_space).unwrap_or(text.len());
    if end == 0 {
        return None;
    }
    Some(Tag {
        name: text[..end].to_ascii_lowercase(),
        closing,
        self_closing,
        attributes: text[end..].to_owned(),
    })
}

pub(crate) enum Token<'a> {
    Text(&'a str),
    Tag(Tag),
}

/// A document as text and tags. Comments and declarations are left out.
pub(crate) struct Scanner<'a> {
    html: &'a str,
    /// The same bytes in ASCII lower case, so that positions in one are positions in the other.
    lower: String,
    at: usize,
}

impl<'a> Scanner<'a> {
    pub(crate) fn new(html: &'a str) -> Self {
        Self {
            html,
            lower: html.to_ascii_lowercase(),
            at: 0,
        }
    }

    fn closing_start(&self, name: &str) -> Option<usize> {
        self.lower[self.at..]
            .find(&format!("</{name}"))
            .map(|found| self.at + found)
    }

    /// Everything up to the closing tag of `name`, which is consumed with it.
    pub(crate) fn take_element(&mut self, name: &str) -> &'a str {
        let html = self.html;
        let from = self.at;
        let Some(start) = self.closing_start(name) else {
            self.at = html.len();
            return &html[from..];
        };
        self.at = html[start..]
            .find('>')
            .map_or(html.len(), |end| start + end + 1);
        &html[from..start]
    }
}

impl<'a> Iterator for Scanner<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        let html = self.html;
        loop {
            let rest = &html[self.at..];
            if rest.is_empty() {
                return None;
            }
            // A `<` that no name follows is text, as in `1 < 2`.
            let open = rest.match_indices('<').map(|(at, _)| at).find(|at| {
                rest[at + 1..]
                    .starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?'))
            });
            match open {
                None => {
                    self.at = html.len();
                    return Some(Token::Text(rest));
                }
                Some(0) => {}
                Some(open) => {
                    self.at += open;
                    return Some(Token::Text(&rest[..open]));
                }
            }
            if let Some(comment) = rest.strip_prefix("<!--") {
                self.at = comment
                    .find("-->")
                    .map_or(html.len(), |end| self.at + 4 + end + 3);
                continue;
            }
            let Some(close) = rest.find('>') else {
                self.at = html.len();
                return Some(Token::Text(rest));
            };
            self.at += close + 1;
            if let Some(tag) = parse_tag(&rest[1..close]) {
                return Some(Token::Tag(tag));
            }
        }
    }
}
