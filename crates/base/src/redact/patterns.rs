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
         gh[pousr]_|github_pat_|AIza|AKIA|ASIA|AIDA|AROA|AIPA|ANPA|ANVA|ASCA|sk-|Bearer|\
         xox[abposr]-|k_live_|k_test_|glpat-|npm_|hf_",
    )
});

static PEM: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        "-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----(?s:.)*?-----END (?:[A-Z0-9 ]+ )?PRIVATE KEY-----",
    )
});

/// JWT, GitHub, Google, AWS, OpenAI, Slack, Stripe, GitLab, npm and Hugging Face, each with its
/// own fixed start.
static TOKENS: LazyLock<[Regex; 6]> = LazyLock::new(|| {
    [
        r"(?-u:\b)eyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]*",
        r"(?-u:\b)(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,})(?-u:\b)",
        r"(?-u:\b)AIza[0-9A-Za-z_-]{35}(?-u:\b)",
        r"(?-u:\b)(?:AKIA|ASIA|AIDA|AROA|AIPA|ANPA|ANVA|ASCA)[A-Z0-9]{16}(?-u:\b)",
        r"(?-u:\b)sk-[A-Za-z0-9_-]{8,}(?-u:\b)",
        r"(?-u:\b)(?:xox[abposr]-[A-Za-z0-9-]{10,}|[sr]k_(?:live|test)_[A-Za-z0-9]{16,}|glpat-[A-Za-z0-9_-]{20,}|npm_[A-Za-z0-9]{36}|hf_[A-Za-z0-9]{30,})",
    ]
    .map(regex)
});

static BEARER: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?-u:\b)((?i-u:Bearer)\s+)([A-Za-z0-9\-._~+/]{8,}={0,2})"));

static STEM: LazyLock<Regex> =
    LazyLock::new(|| regex("(?i-u)authorization|api[_-]?key|token|secret|password|passwd|cookie"));

pub(super) fn redact_patterns(text: &str) -> Cow<'_, str> {
    then(redact_address_passwords(text), redact_formats)
}

/// The password in `scheme://user:password@host`, read from the shape of the address alone.
fn redact_address_passwords(text: &str) -> Cow<'_, str> {
    let ends_host = |char: char| {
        matches!(char, '/' | '?' | '#' | '"' | '\'' | '`' | '\\') || char.is_whitespace()
    };
    let mut edits = Edits::new(text);
    for (at, separator) in text.match_indices("://") {
        let start = at + separator.len();
        let authority = text[start..].split(ends_host).next().unwrap_or_default();
        let Some((user, _)) = authority.rsplit_once('@') else {
            continue;
        };
        let Some((name, password)) = user.split_once(':') else {
            continue;
        };
        // `{password}`, `${PASS}` and `<password>` cannot stand in an address: a template.
        let is_template = password.starts_with(['{', '<']) && password.ends_with(['}', '>'])
            || password.starts_with("${") && password.ends_with('}');
        if !password.is_empty() && !is_template {
            let from = start + name.len() + 1;
            edits.replace(from..start + user.len(), &mask_value(password));
        }
    }
    edits.finish()
}

fn redact_formats(text: &str) -> Cow<'_, str> {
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
        let said = &text[name.clone()];
        if !contains_stem(said) {
            continue;
        }
        let Some(start) = after_separator(text, name.end) else {
            if let Some(value) = flag_value(text, &name) {
                from = value.end;
                edits.replace(value.clone(), &mask_value(&text[value]));
            }
            continue;
        };
        let end = text[start..]
            .find(['\r', '\n', '"', '\''])
            .map_or(text.len(), |at| start + at);
        // `max_tokens: 4000` and `Design tokens: colors and spacing` hold no credential.
        let value = text[start..end].trim();
        let is_word = value.len() >= 8 && !value.contains(char::is_whitespace);
        let is_number = value.bytes().all(|byte| byte.is_ascii_digit());
        if !names_a_value(said) && (!is_word || is_number) {
            continue;
        }
        from = from.max(end);
        edits.replace(start..end, &mask_value(&text[start..end]));
    }
    edits.finish()
}

/// The word after `--password`.
fn flag_value(text: &str, name: &Range<usize>) -> Option<Range<usize>> {
    let said = &text[name.clone()];
    let rest = text[name.end..].strip_prefix(' ')?;
    if !said.starts_with("--") || !names_a_value(said) || rest.starts_with(['-', ' ']) {
        return None;
    }
    let len = rest
        .find(|char: char| char.is_whitespace() || matches!(char, '"' | '\''))
        .unwrap_or(rest.len());
    let start = name.end + 1;
    (len > 0).then(|| start..start + len)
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
