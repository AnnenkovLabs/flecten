//! Passwords and codes that went into a page. No request to a model may carry them, in any form a
//! page or a tool could give them back.

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// One text and the placeholder that stands for it.
struct Form {
    text: String,
    token: Arc<str>,
    /// It counts only between other characters than letters and digits.
    whole: bool,
}

/// The longest first: a shorter form can be a part of a longer one.
static FORMS: Mutex<Vec<Form>> = Mutex::new(Vec::new());

fn forms() -> MutexGuard<'static, Vec<Form>> {
    FORMS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// From now on `hide_used_secrets` puts `token` in place of each of `texts`. The first token of a
/// text stays.
pub fn hide_from_models(texts: Vec<String>, token: &str, whole: bool) {
    let token: Arc<str> = token.into();
    let mut forms = forms();
    let mut known: HashSet<String> = forms.iter().map(|form| form.text.clone()).collect();
    for text in texts {
        if !text.is_empty() && known.insert(text.clone()) {
            let token = Arc::clone(&token);
            forms.push(Form { text, token, whole });
        }
    }
    forms.sort_by_key(|form| std::cmp::Reverse(form.text.len()));
}

/// Whether anything has to be hidden at all.
pub fn has_used_secrets() -> bool {
    !forms().is_empty()
}

/// The text without the passwords and codes that were used; borrowed when there is none in it.
pub fn hide_used_secrets(text: &str) -> Cow<'_, str> {
    // A placeholder is a piece of its own, so no other secret is looked for inside it.
    let mut pieces = vec![Piece::Text(text)];
    for form in forms().iter() {
        if pieces
            .iter()
            .any(|piece| matches!(piece, Piece::Text(text) if text.contains(&form.text)))
        {
            pieces = pieces
                .into_iter()
                .flat_map(|piece| cut(piece, form))
                .collect();
        }
    }
    if let [Piece::Text(text)] = pieces[..] {
        return text.into();
    }
    let texts = pieces.iter().map(|piece| match piece {
        Piece::Text(text) => *text,
        Piece::Token(token) => token,
    });
    texts.collect::<String>().into()
}

enum Piece<'a> {
    Text(&'a str),
    Token(Arc<str>),
}

fn cut<'a>(piece: Piece<'a>, form: &Form) -> Vec<Piece<'a>> {
    let Piece::Text(text) = piece else {
        return vec![piece];
    };
    let mut pieces = Vec::new();
    let mut from = 0;
    for (at, found) in text.match_indices(&form.text) {
        let end = at + found.len();
        let before = text[..at].chars().next_back();
        let after = text[end..].chars().next();
        if form.whole && (before.is_some_and(is_word_char) || after.is_some_and(is_word_char)) {
            continue;
        }
        pieces.push(Piece::Text(&text[from..at]));
        pieces.push(Piece::Token(Arc::clone(&form.token)));
        from = end;
    }
    pieces.push(Piece::Text(&text[from..]));
    pieces
}

/// Letters of any script with case, digits and `_`.
pub fn is_word_char(char: char) -> bool {
    char == '_' || char.is_ascii_digit() || !char.to_lowercase().eq(char.to_uppercase())
}
