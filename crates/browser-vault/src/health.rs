//! Judged on this computer only; passwords are never sent anywhere.

use std::collections::HashSet;

use fl_base::utf16;

const COMMON: &str = "password password1 password123 passw0rd 123456 1234567 12345678 123456789 \
    1234567890 qwerty qwerty123 qwertyuiop abc123 111111 123123 1q2w3e4r iloveyou admin admin123 \
    welcome welcome1 monkey dragon sunshine princess football baseball superman batman trustno1 \
    letmein master shadow michael login starwars whatever freedom secret changeme default p@ssw0rd";

fn has_case(char: char) -> bool {
    !char.to_lowercase().eq(char.to_uppercase())
}

fn classes(password: &str) -> usize {
    let has = |kind: fn(char) -> bool| usize::from(password.contains(kind));
    has(has_case)
        + has(|char| char.is_ascii_digit())
        + has(|char| !has_case(char) && !char.is_ascii_digit())
}

/// Short, repetitive, well known, one kind of character, or made of the account's own name.
pub(crate) fn is_weak(password: &str, username: &str, sites: &[String]) -> bool {
    let lower = password.to_lowercase();
    let length = utf16::len(password);
    let different = password.chars().collect::<HashSet<_>>().len();
    if length < 8 || different < 5 || COMMON.split(' ').any(|common| common == lower) {
        return true;
    }
    if classes(password) < 2 && length < 14 {
        return true;
    }
    let sites = sites.iter().filter_map(|site| site.split('.').next());
    let mut names = username.split('@').next().into_iter().chain(sites);
    names.any(|name| utf16::len(name) >= 4 && lower.contains(&name.to_lowercase()))
}
