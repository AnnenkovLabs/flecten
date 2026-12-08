use napi::bindgen_prelude::*;
use napi_derive::napi;
use rustc_hash::{FxHashMap, FxHashSet};
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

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

#[napi(object)]
pub struct DictionaryEntryInput {
    pub id: String,
    pub is_local: bool,
    pub term: String,
    pub aliases: Vec<String>,
}

#[napi(object)]
pub struct DictionaryHit {
    pub slot: u32,
    pub matched_alias: String,
}

#[inline]
fn is_js_whitespace(c: char) -> bool {
    c.is_whitespace() || c == '\u{FEFF}'
}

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

fn dictionary_tokens(text: &str) -> Vec<String> {
    let norm = normalize_lower(text);
    let mut out = Vec::new();
    for seg in norm.split_word_bounds() {
        if !is_separator(seg) && seg.chars().any(|c| !is_js_whitespace(c)) {
            out.push(seg.to_owned());
        }
    }
    out
}

fn dictionary_key_and_count(text: &str, out: &mut String) -> usize {
    out.clear();
    let norm = normalize_lower(text);
    let mut count = 0usize;
    for seg in norm.split_word_bounds() {
        if !is_separator(seg) && seg.chars().any(|c| !is_js_whitespace(c)) {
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
fn allows_typo(value: &str) -> bool {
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

fn keyboard_variants(text: &str) -> Vec<String> {
    let mut variants = Vec::with_capacity(5);
    variants.push(text.to_owned());
    let pairs: [(&[char; 33], &[char; 33]); 4] = [
        (&EN_LAYOUT, &RU_LAYOUT),
        (&RU_LAYOUT, &EN_LAYOUT),
        (&EN_LAYOUT, &UK_LAYOUT),
        (&UK_LAYOUT, &EN_LAYOUT),
    ];
    for (from, to) in pairs {
        let mapped = map_layout(text, from, to);
        if !variants.iter().any(|v| v == &mapped) {
            variants.push(mapped);
        }
    }
    variants
}

#[inline]
fn one_typo_chars(a: &[char], b: &[char]) -> bool {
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

#[derive(Clone)]
struct ExactMatch {
    slot: usize,
    matched_alias: String,
}

struct Candidate {
    slot: usize,
    matched_alias: String,
    start: usize,
    end: usize,
    cost: u8,
}

struct TypoKey {
    chars: Vec<char>,
    key: String,
}

/// Persistent native index held across prompts so matching never re-marshals dictionary entries.
#[napi]
pub struct NativeDictionaryIndex {
    ids: Vec<String>,
    is_local: Vec<bool>,
    exact: FxHashMap<String, Vec<ExactMatch>>,
    exact_keys_order: Vec<String>,
    span_limit: usize,
    typo_buckets: Option<Vec<Vec<TypoKey>>>,
}

#[napi]
impl NativeDictionaryIndex {
    #[napi(constructor)]
    pub fn new(entries: Vec<DictionaryEntryInput>) -> Self {
        let mut exact: FxHashMap<String, Vec<ExactMatch>> =
            FxHashMap::with_capacity_and_hasher(entries.len() * 3, Default::default());
        let mut exact_keys_order: Vec<String> = Vec::with_capacity(entries.len() * 3);
        let mut span_limit = 1usize;
        let mut key_buf = String::with_capacity(64);
        let mut ids = Vec::with_capacity(entries.len());
        let mut is_local = Vec::with_capacity(entries.len());

        for (slot, entry) in entries.into_iter().enumerate() {
            ids.push(entry.id);
            is_local.push(entry.is_local);
            let mut add_alias = |alias: &str| {
                let count = dictionary_key_and_count(alias, &mut key_buf);
                if count == 0 {
                    return;
                }
                if count > span_limit {
                    span_limit = count;
                }
                if let Some(list) = exact.get_mut(key_buf.as_str()) {
                    list.push(ExactMatch {
                        slot,
                        matched_alias: alias.to_owned(),
                    });
                } else {
                    let key_owned = key_buf.clone();
                    exact_keys_order.push(key_owned.clone());
                    exact.insert(
                        key_owned,
                        vec![ExactMatch {
                            slot,
                            matched_alias: alias.to_owned(),
                        }],
                    );
                }
            };
            add_alias(&entry.term);
            for alias in &entry.aliases {
                add_alias(alias);
            }
        }

        Self {
            ids,
            is_local,
            exact,
            exact_keys_order,
            span_limit,
            typo_buckets: None,
        }
    }

    fn ensure_typo_buckets(&mut self) -> &[Vec<TypoKey>] {
        if self.typo_buckets.is_none() {
            let mut buckets: Vec<Vec<TypoKey>> = (0..=65).map(|_| Vec::new()).collect();
            for key in &self.exact_keys_order {
                if !allows_typo(key) {
                    continue;
                }
                let chars: Vec<char> = key.chars().collect();
                let len = chars.len();
                buckets[len].push(TypoKey {
                    chars,
                    key: key.clone(),
                });
            }
            self.typo_buckets = Some(buckets);
        }
        self.typo_buckets.as_deref().unwrap()
    }

    #[napi(js_name = "matchPrompt")]
    pub fn match_prompt(&mut self, prompt: String) -> Result<Vec<DictionaryHit>> {
        let words = dictionary_tokens(&prompt);
        if words.is_empty() {
            return Ok(Vec::new());
        }

        let span_limit = self.span_limit;
        let mut candidates: Vec<Candidate> = Vec::new();
        let mut span_key = String::with_capacity(64);
        let mut variant_chars: Vec<char> = Vec::with_capacity(64);
        let mut matches: Vec<(usize, String, u8)> = Vec::new();

        for start in 0..words.len() {
            span_key.clear();
            let max_end = words.len().min(start + span_limit);
            let mut key_char_len = 0usize;
            for end in start..max_end {
                let word = &words[end];
                span_key.push_str(word);
                key_char_len += word.chars().count();
                if key_char_len > 160 {
                    break;
                }

                let variants = if key_char_len >= 5 {
                    keyboard_variants(&span_key)
                } else {
                    vec![span_key.clone()]
                };

                matches.clear();
                for (v_idx, variant) in variants.iter().enumerate() {
                    if let Some(list) = self.exact.get(variant.as_str()) {
                        let cost = if v_idx == 0 { 0u8 } else { 1u8 };
                        for item in list {
                            matches.push((item.slot, item.matched_alias.clone(), cost));
                        }
                    }
                }

                if matches.is_empty() && allows_typo(&span_key) {
                    let _ = self.ensure_typo_buckets();
                    let buckets = self.typo_buckets.as_deref().unwrap();

                    for (v_idx, variant) in variants.iter().enumerate() {
                        variant_chars.clear();
                        variant_chars.extend(variant.chars());
                        let vlen = variant_chars.len();
                        if !(7..=65).contains(&vlen) {
                            continue;
                        }
                        let cost = if v_idx == 0 { 2u8 } else { 3u8 };
                        let lo = vlen.saturating_sub(1).max(8);
                        let hi = (vlen + 1).min(64);
                        for blen in lo..=hi {
                            for tk in &buckets[blen] {
                                if one_typo_chars(&variant_chars, &tk.chars) {
                                    if let Some(list) = self.exact.get(tk.key.as_str()) {
                                        for item in list {
                                            matches.push((
                                                item.slot,
                                                item.matched_alias.clone(),
                                                cost,
                                            ));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                if matches.is_empty() {
                    continue;
                }

                let best = matches.iter().map(|m| m.2).min().unwrap();
                matches.retain(|m| m.2 == best);
                if best <= 1 && matches.iter().any(|m| self.is_local[m.0]) {
                    matches.retain(|m| self.is_local[m.0]);
                }

                let first_slot = matches[0].0;
                if !matches.iter().all(|m| self.ids[m.0] == self.ids[first_slot]) {
                    continue;
                }
                let (slot, matched_alias, cost) = matches[0].clone();
                candidates.push(Candidate {
                    slot,
                    matched_alias,
                    start,
                    end,
                    cost,
                });
            }
        }

        candidates.sort_by(|a, b| {
            a.cost
                .cmp(&b.cost)
                .then_with(|| (b.end - b.start).cmp(&(a.end - a.start)))
                .then_with(|| a.start.cmp(&b.start))
                .then_with(|| self.ids[a.slot].cmp(&self.ids[b.slot]))
        });

        let mut occupied = vec![false; words.len()];
        let mut seen_slots: FxHashSet<usize> = FxHashSet::default();
        let mut found: Vec<Candidate> = Vec::new();

        for candidate in candidates {
            if occupied[candidate.start..=candidate.end].iter().any(|&v| v) {
                continue;
            }
            for slot in &mut occupied[candidate.start..=candidate.end] {
                *slot = true;
            }
            if seen_slots.insert(candidate.slot) {
                found.push(candidate);
            }
        }

        found.sort_by_key(|c| c.start);
        Ok(found
            .into_iter()
            .map(|c| DictionaryHit {
                slot: c.slot as u32,
                matched_alias: c.matched_alias,
            })
            .collect())
    }
}
