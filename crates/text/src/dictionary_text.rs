//! Word boundaries, keyboard layouts and typo distance for dictionary matching.

use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

use crate::js;

const EN_LAYOUT: [char; 33] = [
    '`', 'q', 'w', 'e', 'r', 't', 'y', 'u', 'i', 'o', 'p', '[', ']', 'a', 's', 'd', 'f', 'g', 'h',
    'j', 'k', 'l', ';', '\'', 'z', 'x', 'c', 'v', 'b', 'n', 'm', ',', '.',
];
const RU_LAYOUT: [char; 33] = [
    'ё', 'й', 'ц', 'у', 'к', 'е', 'н', 'г', 'ш', 'щ', 'з', 'х', 'ъ', 'ф', 'ы', 'в', 'а', 'п', 'р',
    'о', 'л', 'д', 'ж', 'э', 'я', 'ч', 'с', 'м', 'и', 'т', 'ь', 'б', 'ю',
];
const UK_LAYOUT: [char; 33] = [
    '\'', 'й', 'ц', 'у', 'к', 'е', 'н', 'г', 'ш', 'щ', 'з', 'х', 'ї', 'ф', 'і', 'в', 'а', 'п', 'р',
    'о', 'л', 'д', 'ж', 'є', 'я', 'ч', 'с', 'м', 'и', 'т', 'ь', 'б', 'ю',
];

#[inline]
fn is_separator(seg: &str) -> bool {
    matches!(seg, "-" | "\u{2010}" | "\u{2011}" | "\u{2012}" | "\u{2013}")
}

fn normalize_lower(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let nfkc: String = text.nfkc().collect();
    nfkc.to_lowercase()
}

pub(super) fn dictionary_tokens(text: &str) -> Vec<String> {
    let norm = normalize_lower(text);
    let mut out = Vec::new();
    for seg in norm.split_word_bounds() {
        if !is_separator(seg) && seg.chars().any(|c| !js::is_space(c)) {
            out.push(seg.to_owned());
        }
    }
    out
}

pub(super) fn dictionary_key_and_count(text: &str, out: &mut String) -> usize {
    out.clear();
    let norm = normalize_lower(text);
    let mut count = 0usize;
    for seg in norm.split_word_bounds() {
        if !is_separator(seg) && seg.chars().any(|c| !js::is_space(c)) {
            out.push_str(seg);
            count += 1;
        }
    }
    count
}

#[inline]
fn is_word_like_char(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric();
    }
    if c.is_alphabetic() {
        return true;
    }
    let cp = c as u32;
    matches!(
        cp,
        0x0660..=0x0669
            | 0x06F0..=0x06F9
            | 0x07C0..=0x07C9
            | 0x0966..=0x096F
            | 0x09E6..=0x09EF
            | 0x0A66..=0x0A6F
            | 0x0AE6..=0x0AEF
            | 0x0B66..=0x0B6F
            | 0x0BE6..=0x0BEF
            | 0x0C66..=0x0C6F
            | 0x0CE6..=0x0CEF
            | 0x0D66..=0x0D6F
            | 0x0DE6..=0x0DEF
            | 0x0E50..=0x0E59
            | 0x0ED0..=0x0ED9
            | 0x0F20..=0x0F29
            | 0x1040..=0x1049
            | 0x1090..=0x1099
            | 0x17E0..=0x17E9
            | 0x1810..=0x1819
            | 0x1946..=0x194F
            | 0x19D0..=0x19D9
            | 0xFF10..=0xFF19
    )
}

#[inline]
pub(super) fn allows_typo(value: &str) -> bool {
    let mut len = 0usize;
    for c in value.chars() {
        len += 1;
        if len > 64 || !is_word_like_char(c) {
            return false;
        }
    }
    len >= 8
}

#[inline]
fn map_layout(text: &str, from: &[char; 33], to: &[char; 33]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    for c in text.chars() {
        let mut mapped = c;
        for (i, &fc) in from.iter().enumerate() {
            if fc == c {
                mapped = to[i];
                break;
            }
        }
        out.push(mapped);
    }
    out
}

/// The text as it is, and as if another keyboard layout had been on. A layout maps single
/// characters, so the variants of joined words are the joined variants of the words.
pub(super) fn keyboard_variants(text: &str) -> [String; 5] {
    [
        text.to_owned(),
        map_layout(text, &EN_LAYOUT, &RU_LAYOUT),
        map_layout(text, &RU_LAYOUT, &EN_LAYOUT),
        map_layout(text, &EN_LAYOUT, &UK_LAYOUT),
        map_layout(text, &UK_LAYOUT, &EN_LAYOUT),
    ]
}

#[inline]
pub(super) fn one_typo_chars(a: &[char], b: &[char]) -> bool {
    let la = a.len();
    let lb = b.len();
    if la.abs_diff(lb) > 1 {
        return false;
    }
    let min_len = la.min(lb);
    let mut idx = 0usize;
    while idx < min_len && a[idx] == b[idx] {
        idx += 1;
    }
    if idx == min_len {
        return true;
    }
    if la != lb {
        let (longer, shorter) = if la > lb { (a, b) } else { (b, a) };
        return longer[idx + 1..] == shorter[idx..];
    }
    a[idx + 1..] == b[idx + 1..]
        || (idx + 1 < la
            && a[idx] == b[idx + 1]
            && a[idx + 1] == b[idx]
            && a[idx + 2..] == b[idx + 2..])
}
