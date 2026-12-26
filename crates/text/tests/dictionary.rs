use fl_text::{DictionaryEntry, DictionaryIndex};

fn entry(id: &str, term: &str, aliases: &[&str]) -> DictionaryEntry {
    DictionaryEntry {
        id: id.into(),
        is_local: false,
        term: term.into(),
        aliases: aliases.iter().map(|a| (*a).into()).collect(),
    }
}

fn ids(prompt: &str, entries: &[DictionaryEntry]) -> Vec<String> {
    let index = DictionaryIndex::new(entries.to_vec());
    let hits = index.match_prompt(prompt);
    hits.iter().map(|h| entries[h.slot].id.clone()).collect()
}

#[test]
fn matches_variants_typos_and_wrong_layouts() {
    let entries = [entry("vibe-coding", "vibe coding", &["вайбкодинг"])];
    for prompt in [
        "VIBE-CODING",
        "ＶＩＢＥ　ＣＯＤＩＮＧ",
        "Вайбкодинг",
        "vibecodign",
        "вайпкодинг",
        "мшиусщвштп",
    ] {
        assert_eq!(ids(prompt, &entries), ["vibe-coding"], "{prompt}");
    }
    assert!(ids("vibecodingness", &entries).is_empty());
}

#[test]
fn finds_one_typo_at_every_place() {
    for key in ["abcdefgh", "вайбкодинг"] {
        let entries = [entry("it", key, &[])];
        let chars: Vec<char> = key.chars().collect();
        let mut typos = vec![[&chars[..], &['q']].concat()];
        for at in 0..chars.len() {
            let mut inserted = chars.clone();
            inserted.insert(at, 'q');
            let mut removed = chars.clone();
            removed.remove(at);
            let mut replaced = chars.clone();
            replaced[at] = 'q';
            let mut swapped = chars.clone();
            swapped.swap(at, (at + 1).min(chars.len() - 1));
            typos.extend([inserted, removed, replaced, swapped]);
        }
        for typo in typos.into_iter().filter(|typo| typo.len() >= 8) {
            let typo = String::from_iter(typo);
            assert_eq!(ids(&typo, &entries), ["it"], "{typo}");
        }
    }
}

#[test]
fn abstains_when_ambiguous_and_prefers_longest_and_local() {
    let close = [
        entry("first", "abcdefgh", &[]),
        entry("second", "abcdefgi", &[]),
    ];
    assert!(ids("abcdefgj", &close).is_empty());
    assert_eq!(ids("abcdefgi", &close), ["second"]);

    let glass = [
        entry("glass", "Glass", &[]),
        entry("liquid", "Liquid Glass", &[]),
    ];
    assert_eq!(ids("Liquid Glass and Liquid Glass", &glass), ["liquid"]);
    assert!(ids("Liquid. Glass", &glass[1..]).is_empty());

    let mut local = entry("mine", "shared", &[]);
    local.is_local = true;
    let shared = [entry("public", "shared", &[]), local];
    assert_eq!(ids("shared", &shared), ["mine"]);
}
