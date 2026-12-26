//! Finds the person's values in a text.

use std::collections::HashSet;

use fl_base::redact::is_word_char;
use fl_base::utf16;
use fl_proto_services::browser::BrowserPrivacy;

use super::placeholders::is_email;
use super::{Placeholder, PlaceholderKind, SHORTEST, tokens};
use crate::sites::is_under;

/// Values in lower case with the token that stands for them. One without a token is a value the
/// model may see; it keeps a shorter one inside it, such as a name in an email.
pub(super) struct Wanted(Vec<(String, Option<String>)>);

impl Wanted {
    pub fn new(privacy: &BrowserPrivacy, entries: &[Placeholder], host: Option<&str>) -> Self {
        let is_own = |entry: &&Placeholder| {
            host.zip(entry.site.as_deref())
                .is_some_and(|(host, site)| is_under(host, site))
        };
        let mut seen = HashSet::new();
        // Contacts come first; on a username's own site its placeholder wins.
        let ordered = entries.iter().filter(is_own).chain(entries);
        let wanted = ordered.filter_map(|entry| {
            let value = fold(&entry.value).0;
            let is_new = utf16::len(&value) >= SHORTEST && seen.insert(value.clone());
            is_new.then(|| {
                (
                    value,
                    is_hidden(entry, privacy).then(|| entry.token.clone()),
                )
            })
        });
        Self(wanted.collect())
    }

    /// Replaces whole occurrences, case ignored, leaving placeholders that are already there.
    pub fn hide(&self, text: &str) -> String {
        let (folded, origins) = fold(text);
        let spans = tokens(text);
        let mut matches = Vec::new();
        for (value, token) in &self.0 {
            let mut from = 0;
            while let Some(at) = folded[from..].find(value).map(|at| from + at) {
                from = at + folded[at..].chars().next().map_or(1, char::len_utf8);
                // Half of a letter that became two when it was folded is no match.
                let (Some(start), Some(end)) = (origins[at], origins[at + value.len()]) else {
                    continue;
                };
                let is_inside = is_in_word(text, start) || is_in_word(text, end);
                if !is_inside && !spans.iter().any(|(from, to)| start < *to && end > *from) {
                    matches.push((start, end, token));
                }
            }
        }
        matches.sort_by_key(|(start, end, _)| (*start, std::cmp::Reverse(*end)));
        let mut out = String::new();
        let mut from = 0;
        for (start, end, token) in matches {
            if start >= from {
                out.push_str(&text[from..start]);
                out.push_str(token.as_deref().unwrap_or(&text[start..end]));
                from = end;
            }
        }
        out + &text[from..]
    }
}

/// Whether the place `at` has a letter or digit on both sides.
fn is_in_word(text: &str, at: usize) -> bool {
    let before = text[..at].chars().next_back().is_some_and(is_word_char);
    before && text[at..].chars().next().is_some_and(is_word_char)
}

/// The text in lower case, and for each byte of it the place in the text where that letter starts.
fn fold(text: &str) -> (String, Vec<Option<usize>>) {
    let mut folded = String::with_capacity(text.len());
    let mut origins = Vec::with_capacity(text.len() + 1);
    for (at, char) in text.char_indices() {
        origins.push(Some(at));
        folded.extend(char.to_lowercase());
        origins.resize(folded.len(), None);
    }
    origins.push(Some(text.len()));
    (folded, origins)
}

fn is_hidden(entry: &Placeholder, privacy: &BrowserPrivacy) -> bool {
    match entry.kind {
        PlaceholderKind::Username => {
            privacy.hide_usernames || (privacy.hide_emails && is_email(&entry.value))
        }
        PlaceholderKind::Email => privacy.hide_emails,
        PlaceholderKind::Contact if is_email(&entry.value) => privacy.hide_emails,
        PlaceholderKind::Contact => privacy.hide_contacts,
    }
}
