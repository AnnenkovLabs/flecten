//! Language tags as models and settings write them.

/// Codes with three letters or an old spelling, each with the code everybody else uses.
const ALIASES: [(&str, &str); 48] = [
    ("ara", "ar"),
    ("bel", "be"),
    ("ben", "bn"),
    ("bul", "bg"),
    ("cat", "ca"),
    ("ces", "cs"),
    ("cze", "cs"),
    ("dan", "da"),
    ("deu", "de"),
    ("ell", "el"),
    ("eng", "en"),
    ("est", "et"),
    ("fas", "fa"),
    ("fin", "fi"),
    ("fra", "fr"),
    ("fre", "fr"),
    ("ger", "de"),
    ("heb", "he"),
    ("hin", "hi"),
    ("hrv", "hr"),
    ("hun", "hu"),
    ("ind", "id"),
    ("ita", "it"),
    ("jpn", "ja"),
    ("kat", "ka"),
    ("kaz", "kk"),
    ("kor", "ko"),
    ("lav", "lv"),
    ("lit", "lt"),
    ("nld", "nl"),
    ("nor", "no"),
    ("pol", "pl"),
    ("por", "pt"),
    ("ron", "ro"),
    ("rus", "ru"),
    ("slk", "sk"),
    ("slv", "sl"),
    ("spa", "es"),
    ("srp", "sr"),
    ("swe", "sv"),
    ("tha", "th"),
    ("tur", "tr"),
    ("ukr", "uk"),
    ("vie", "vi"),
    ("zho", "zh"),
    ("iw", "he"),
    ("in", "id"),
    ("ji", "yi"),
];

/// The language of a text that has none, or none that can be told.
pub(super) const UNKNOWN: &str = "und";

fn is_language(part: &str) -> bool {
    matches!(part.len(), 2 | 3 | 5..=8) && part.bytes().all(|byte| byte.is_ascii_alphabetic())
}

fn canonical_language(part: &str) -> String {
    let part = part.to_ascii_lowercase();
    let alias = ALIASES.iter().find(|(alias, _)| *alias == part);
    alias.map_or(part, |(_, language)| (*language).to_owned())
}

/// The language without script and region; nothing when it is no language tag.
pub(super) fn base_language(tag: &str) -> Option<String> {
    let mut parts = tag.split('-');
    let language = parts.next().filter(|part| is_language(part))?;
    let is_valid = parts.all(|part| {
        (1..=8).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
    });
    is_valid.then(|| canonical_language(language))
}

/// The language a translator found in a text.
pub(super) fn detected_language(tag: &str) -> Option<String> {
    if tag == UNKNOWN {
        return Some(UNKNOWN.to_owned());
    }
    base_language(tag)
}

/// The tag with the usual case of its parts: `pt-br` becomes `pt-BR`, `zh-hans` `zh-Hans`.
pub(super) fn canonical_tag(tag: &str) -> Option<String> {
    let mut canonical = base_language(tag)?;
    let mut is_extension = false;
    for part in tag.split('-').skip(1) {
        let part = part.to_ascii_lowercase();
        canonical.push('-');
        match part.len() {
            2 if !is_extension => canonical.push_str(&part.to_ascii_uppercase()),
            4 if !is_extension && part.as_bytes()[0].is_ascii_alphabetic() => {
                canonical.push_str(&part[..1].to_ascii_uppercase());
                canonical.push_str(&part[1..]);
            }
            length => {
                is_extension |= length == 1;
                canonical.push_str(&part);
            }
        }
    }
    Some(canonical)
}

/// Whether the tag names English in any region.
pub(crate) fn is_english(tag: &str) -> bool {
    base_language(tag).is_some_and(|language| language == "en")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_get_their_usual_form() {
        let canonical = |tag| canonical_tag(tag).unwrap_or_default();
        assert_eq!(canonical("PT-br"), "pt-BR");
        assert_eq!(canonical("zh-hans-cn"), "zh-Hans-CN");
        assert_eq!(canonical("rus"), "ru");
        assert_eq!(canonical("not a tag"), "");
        assert_eq!(base_language("en-GB").as_deref(), Some("en"));
        assert!(is_english("eng") && is_english("EN") && !is_english("uk"));
    }
}
