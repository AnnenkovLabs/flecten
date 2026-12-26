use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::LazyLock;

/// One base character per entry, in the root order of the Unicode collation (CLDR).
const SYMBOLS: &str =
    "\t\n\u{b}\u{c}\r _-,;:!¡?¿.…·'\"«»()[]{}§¶@*/\\&#%`´^¯¨¸°©®←→↑↓+±÷×<=>¬|¦~¤¢$£¥€0123456789";

/// Letters of one base stand together, the plain one first; only their accents tell them apart.
const LETTERS: &str = "aáàăâåäãąā b cćĉčċç dďđð eéèĕêěëėęē f gğĝġģ hĥħ iíìĭîïĩİįī ı jĵ kķ lĺľļłŀ \
    m nńňñņ ŋ oóòŏôöőõøō p q ĸ rŕřŗ sśŝšşſ tťţ ŧ uúùŭûůüűũųū v wŵ x yýŷÿ zźžż þ \
    αά β γ δ εέ ζ ηή θ ιίϊΐ κ λ μ ν ξ οό π ρ σς τ υύϋΰ φ χ ψ ωώ \
    аӑӓ әӛ ӕ б в гѓґ ғ ӻ ҕ ӷ д ԁ ђ ԃ ҙ еѐӗё є жӂӝ ԫ җ зӟ ԅ ԑ ѕ ӡ ԇ иѝӥӣ ҋ ії й ј кќ қ ӄ ҡ ҟ ҝ ԟ ԛ \
    л ӆ ԯ ԓ ԡ љ ԉ ԕ м ӎ н ԩ ӊ ң ӈ ԣ ҥ њ ԋ оӧ өӫ п ԥ ҧ ҁ р ҏ ԗ с ԍ ҫ т ԏ ҭ ћ уўӱӳӯ ү ұ ѹ ф х ӽ ӿ ҳ \
    һ ԧ ѡ ѿ ѽ ѻ ц ҵ чӵ ԭ ҷ ӌ ҹ ҽ ҿ џ ш щ ъ ыӹ ь ҍ ѣ эӭ ю я ԙ ѥ ѧ ѫ ѩ ѭ ѯ ѱ ѳ ѵѷ ҩ ԝ ӏ";

static WEIGHTS: LazyLock<HashMap<char, (u32, u32)>> = LazyLock::new(|| {
    let mut weights = HashMap::new();
    let mut base = 0;
    for char in SYMBOLS.chars() {
        base += 1;
        weights.insert(char, (base, 0));
    }
    for group in LETTERS.split_whitespace() {
        base += 1;
        for (accent, char) in (0..).zip(group.chars()) {
            weights.insert(char, (base, accent));
        }
    }
    weights
});

/// The weights of one character: base, accent, case.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Weight(u32, u32, u32);

/// Compares names and paths as `localeCompare` does in English: punctuation, then digits, then
/// letters; accents decide between equal letters, and lowercase goes before uppercase last.
///
/// Exact for ASCII, Latin-1, Latin Extended-A, modern Greek and Cyrillic. Other characters follow
/// those in code point order, and digits compare one by one (`a10` before `a2`).
pub fn locale_compare(left: &str, right: &str) -> Ordering {
    let left = weights(left);
    let right = weights(right);
    let by = |part: fn(&Weight) -> u32| {
        let present = |weight: &u32| *weight > 0;
        left.iter()
            .map(part)
            .filter(present)
            .cmp(right.iter().map(part).filter(present))
    };
    by(|weight| weight.0)
        .then_with(|| by(|weight| weight.1))
        .then_with(|| by(|weight| weight.2))
}

fn weights(text: &str) -> Vec<Weight> {
    let mut weights = Vec::with_capacity(text.len());
    for char in text.chars() {
        let pair = match char {
            'ß' => Some(('s', 's')),
            'æ' | 'Æ' => Some(('a', 'e')),
            'œ' | 'Œ' => Some(('o', 'e')),
            _ => None,
        };
        match pair {
            Some((first, second)) => {
                let case = 3 + u32::from(char.is_uppercase());
                weights.push(Weight(weight(first).0, 1, case));
                weights.push(Weight(weight(second).0, 1, case));
            }
            None if is_ignored(char) => {}
            // An accent written as a character of its own belongs to the letter before it.
            None if ('\u{300}'..='\u{36f}').contains(&char) => {
                match weights.last_mut() {
                    Some(letter) => letter.1 = letter.1 * 0x400 + (char as u32 - 0x2ff),
                    None => weights.push(Weight(0, 1 + char as u32, 0)),
                };
            }
            None => weights.push(weight(char)),
        }
    }
    weights
}

fn weight(char: char) -> Weight {
    let known = &*WEIGHTS;
    let mut lowercase = char.to_lowercase();
    let lower = match (lowercase.next(), lowercase.next()) {
        (Some(lower), None) => lower,
        _ => char,
    };
    // The lowest weight of a part is 1: a part that is missing compares as nothing.
    let case = 1 + u32::from(lower != char);
    match known.get(&lower) {
        Some((base, accent)) => Weight(*base, 1 + accent, case),
        None => Weight(0x1_0000 + lower as u32, 1, case),
    }
}

/// Control characters and the soft hyphen count for nothing.
fn is_ignored(char: char) -> bool {
    (char.is_control() && !('\t'..='\r').contains(&char)) || char == '\u{ad}'
}
