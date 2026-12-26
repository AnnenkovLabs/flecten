//! New passwords and passphrases.

use std::sync::LazyLock;

use fl_proto_services::browser::PasswordOptions;

use crate::crypto::random_below;

/// Short everyday English words for passphrases, written for Flecten.
static WORDS: LazyLock<Vec<&str>> =
    LazyLock::new(|| include_str!("words.txt").split_whitespace().collect());

const LETTERS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &str = "0123456789";
const SYMBOLS: &str = "!@#$%^&*-_=+?";

fn pick(from: &str) -> &str {
    let at = random_below(from.len());
    &from[at..=at]
}

fn passphrase(options: PasswordOptions) -> String {
    let count = options.length.clamp(3, 12) as usize;
    let mut words: Vec<String> = (0..count)
        .map(|_| WORDS[random_below(WORDS.len())].to_owned())
        .collect();
    if options.digits {
        words[random_below(count)] += &(10 + random_below(90)).to_string();
    }
    words.join(if options.symbols { pick(SYMBOLS) } else { "-" })
}

/// A new password. The length is brought inside its limits.
pub fn generate_password(options: PasswordOptions) -> String {
    if options.words {
        return passphrase(options);
    }
    let mut sets = vec![LETTERS];
    sets.extend(options.digits.then_some(DIGITS));
    sets.extend(options.symbols.then_some(SYMBOLS));
    let alphabet = sets.concat();
    // Drawn again until every chosen kind is in it, so all accepted passwords stay equally likely.
    loop {
        let password: String = (0..options.length.clamp(8, 128))
            .map(|_| pick(&alphabet))
            .collect();
        if sets
            .iter()
            .all(|set| password.contains(|char| set.contains(char)))
        {
            return password;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_and_passphrases_carry_what_was_asked_for() {
        let unique: std::collections::HashSet<_> = WORDS.iter().collect();
        assert_eq!(unique.len(), WORDS.len());
        assert!((1_501..=2_000).contains(&WORDS.len()));
        let options = PasswordOptions {
            length: 8,
            digits: true,
            symbols: true,
            words: false,
        };
        for _ in 0..50 {
            let password = generate_password(options);
            assert_eq!(password.len(), 8);
            assert!(password.contains(|char| DIGITS.contains(char)));
            assert!(password.contains(|char| SYMBOLS.contains(char)));
        }
        let words = PasswordOptions {
            length: 4,
            digits: false,
            symbols: false,
            words: true,
        };
        let phrase = generate_password(words);
        assert_eq!(phrase.split('-').count(), 4);
        assert!(phrase.split('-').all(|word| WORDS.contains(&word)));
    }
}
