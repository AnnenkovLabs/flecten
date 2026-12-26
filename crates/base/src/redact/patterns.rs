use std::borrow::Cow;
use std::ops::Range;
use std::sync::LazyLock;

use regex::{Captures, Regex};

use super::edits::Edits;
use super::mask::{PEM_MASK, mask_token, mask_value};
use super::then;

/// The longest part of a name before and after the word that makes it a credential.
const MAX_AFFIX: usize = 64;

fn regex(source: &str) -> Regex {
    Regex::new(source).expect("the pattern is valid")
}

/// Every step needs one of these fragments: text without them is done after one fast search.
static CANDIDATE: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        "(?i-u)authorization|api[_-]?key|token|secret|password|passwd|cookie|-----BEGIN|eyJ|\
         gh[pousr]_|github_pat_|AIza|AKIA|ASIA|AIDA|AROA|AIPA|ANPA|ANVA|ASCA|sk-|Bearer",
    )
});

static PEM: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        "-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----(?s:.)*?-----END (?:[A-Z0-9 ]+ )?PRIVATE KEY-----",
    )
});

/// JWT, GitHub, Google, AWS and OpenAI, each with its own fixed start.
static TOKENS: LazyLock<[Regex; 5]> = LazyLock::new(|| {
    [
        r"(?-u:\b)eyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]*",
        r"(?-u:\b)(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,})(?-u:\b)",
        r"(?-u:\b)AIza[0-9A-Za-z_-]{35}(?-u:\b)",
        r"(?-u:\b)(?:AKIA|ASIA|AIDA|AROA|AIPA|ANPA|ANVA|ASCA)[A-Z0-9]{16}(?-u:\b)",
        r"(?-u:\b)sk-[A-Za-z0-9_-]{8,}(?-u:\b)",
    ]
    .map(regex)
});

static BEARER: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?-u:\b)((?i-u:Bearer)\s+)([A-Za-z0-9\-._~+/]{8,}={0,2})"));

static STEM: LazyLock<Regex> =
    LazyLock::new(|| regex("(?i-u)authorization|api[_-]?key|token|secret|password|passwd|cookie"));

pub(super) fn redact_patterns(text: &str) -> Cow<'_, str> {
    if !CANDIDATE.is_match(text) {
        return Cow::Borrowed(text);
    }
    let mut output = PEM.replace_all(text, PEM_MASK);
    for pattern in TOKENS.iter() {
        output = then(output, |text| {
            pattern.replace_all(text, |found: &Captures<'_>| mask_token(&found[0]))
        });
    }
    output = then(output, redact_quoted);
    output = then(output, redact_assigned);
    then(output, |text| {
        BEARER.replace_all(text, |found: &Captures<'_>| {
            format!("{}{}", &found[1], mask_token(&found[2]))
        })
    })
}

/// `api_key = "value"`, `'token': 'value'`: the value up to its closing quote, or to the end of the
/// line when the text was cut before the quote.
fn redact_quoted(text: &str) -> Cow<'_, str> {
    let bytes = text.as_bytes();
    let mut edits = Edits::new(text);
    let mut from = 0;
    while let Some(name) = next_name(text, from) {
        let before = name
            .start
            .checked_sub(1)
            .filter(|at| *at >= from)
            .map(|at| bytes[at]);
        let is_quoted =
            matches!(before, Some(b'"' | b'\'')) && bytes.get(name.end) == before.as_ref();
        from = name.end;
        if !names_a_value(&text[name.clone()]) {
            continue;
        }
        let Some(start) = after_separator(text, name.end + usize::from(is_quoted)) else {
            continue;
        };
        let Some(quote @ (b'"' | b'\'')) = bytes.get(start).copied() else {
            continue;
        };
        let value = start + 1..value_end(text, start + 1, quote);
        from = value.end;
        edits.replace(value.clone(), &mask_value(&text[value]));
    }
    edits.finish()
}

/// `TOKEN=value`, `password: value`: everything up to a quote or the end of the line.
fn redact_assigned(text: &str) -> Cow<'_, str> {
    let mut edits = Edits::new(text);
    let mut from = 0;
    while let Some(name) = next_name(text, from) {
        from = name.end;
        if !contains_stem(&text[name.clone()]) {
            continue;
        }
        let Some(start) = after_separator(text, name.end) else {
            continue;
        };
        let end = text[start..]
            .find(['\r', '\n', '"', '\''])
            .map_or(text.len(), |at| start + at);
        from = from.max(end);
        edits.replace(start..end, &mask_value(&text[start..end]));
    }
    edits.finish()
}

/// The next whole name that contains the word for a credential.
fn next_name(text: &str, from: usize) -> Option<Range<usize>> {
    let is_other = |char: char| !(char.is_ascii_alphanumeric() || matches!(char, '_' | '.' | '-'));
    let stem = STEM.find_at(text, from)?;
    let start = text[from..stem.start()].rfind(is_other).map_or(from, |at| {
        let other = text[from + at..].chars().next().map_or(1, char::len_utf8);
        from + at + other
    });
    let end = text[stem.end()..]
        .find(is_other)
        .map_or(text.len(), |at| stem.end() + at);
    Some(start..end)
}

fn contains_stem(name: &str) -> bool {
    STEM.find_iter(name)
        .any(|stem| stem.start() <= MAX_AFFIX && name.len() - stem.end() <= MAX_AFFIX)
}

/// A quoted value is masked when its name ends with the word: `token_type: "bearer"` is no secret.
fn names_a_value(name: &str) -> bool {
    const ENDINGS: [&str; 9] = [
        "authorization",
        "apikey",
        "api_key",
        "api-key",
        "token",
        "secret",
        "password",
        "passwd",
        "cookie",
    ];
    let lower = name.to_ascii_lowercase();
    let is_secret_key = || {
        let secret = lower.find("secret").filter(|at| *at <= MAX_AFFIX)?;
        lower[secret + 6..]
            .strip_suffix("key")
            .filter(|gap| gap.len() <= MAX_AFFIX)
    };
    ENDINGS.iter().any(|word| {
        lower
            .strip_suffix(word)
            .is_some_and(|start| start.len() <= MAX_AFFIX)
    }) || is_secret_key().is_some()
}

/// Steps over a `:` or `=` with white space around it.
fn after_separator(text: &str, from: usize) -> Option<usize> {
    let rest = text[from..].trim_start();
    let rest = rest.strip_prefix([':', '='])?.trim_start();
    Some(text.len() - rest.len())
}

fn value_end(text: &str, start: usize, quote: u8) -> usize {
    let mut bytes = text.bytes().enumerate().skip(start);
    while let Some((at, byte)) = bytes.next() {
        match byte {
            b'\\' => drop(bytes.next()),
            byte if byte == quote => return at,
            _ => {}
        }
    }
    text[start..]
        .find(['\r', '\n'])
        .map_or(text.len(), |at| start + at)
}
