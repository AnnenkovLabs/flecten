//! The names under which the person's own data reaches a model. The runtime hides and fills with
//! them, and the window puts the values back. Both work them out from the same lists.

use std::collections::HashSet;

use fl_base::redact::is_word_char;
use fl_base::strings::{locale_compare, trim};
use fl_proto_services::browser::{Contact, ContactField};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceholderKind {
    Username,
    Email,
    Contact,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placeholder {
    pub token: String,
    pub value: String,
    pub kind: PlaceholderKind,
    /// The site a username belongs to.
    pub site: Option<String>,
}

/// The part of a login that its placeholder comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedLogin {
    pub id: String,
    pub sites: Vec<String>,
    pub username: String,
    pub created_at: i64,
}

/// Whether a value looks like an email address.
pub(super) fn is_email(value: &str) -> bool {
    let Some((name, host)) = value.split_once('@') else {
        return false;
    };
    // The first dot after the `@` may not follow it at once.
    !name.is_empty() && host.find('.').is_some_and(|at| at > 0) && !value.contains(' ')
}

fn label_name(label: &str) -> String {
    let lower = trim(label).to_lowercase();
    let kept = |char| {
        if is_word_char(char) || char == '-' {
            char
        } else {
            '-'
        }
    };
    lower.chars().map(kept).collect()
}

#[derive(Default)]
struct Names {
    found: Vec<Placeholder>,
    taken: HashSet<String>,
}

impl Names {
    fn add(&mut self, name: &str, value: &str, kind: PlaceholderKind, site: Option<&str>) {
        if value.is_empty() {
            return;
        }
        let mut token = format!("[[{name}]]");
        let mut next = 2;
        while !self.taken.insert(token.clone()) {
            token = format!("[[{name}:{next}]]");
            next += 1;
        }
        self.found.push(Placeholder {
            token,
            value: value.to_owned(),
            kind,
            site: site.map(str::to_owned),
        });
    }
}

/// The placeholders of these contacts and logins.
pub fn placeholders(logins: &[NamedLogin], contacts: &[Contact]) -> Vec<Placeholder> {
    let mut names = Names::default();
    let mut email = 0;
    for contact in contacts {
        let label = label_name(&contact.label);
        for field in ContactField::ALL {
            let kind = match field {
                ContactField::Email => PlaceholderKind::Email,
                _ => PlaceholderKind::Contact,
            };
            let value = contact.fields.get(field).map_or("", String::as_str);
            names.add(&format!("{label}.{}", field.as_str()), value, kind, None);
        }
        for value in &contact.emails {
            email += 1;
            names.add(
                &format!("email:{email}"),
                value,
                PlaceholderKind::Email,
                None,
            );
        }
        for value in &contact.phones {
            names.add(
                &format!("{label}.tel"),
                value,
                PlaceholderKind::Contact,
                None,
            );
        }
    }
    // Oldest first, so a new account never renames the ones before it.
    let mut logins: Vec<&NamedLogin> = logins.iter().collect();
    logins.sort_by(|a, b| {
        let by_age = a.created_at.cmp(&b.created_at);
        by_age.then_with(|| locale_compare(&a.id, &b.id))
    });
    let mut seen = HashSet::new();
    for login in logins {
        let Some(site) = login.sites.first().filter(|site| !site.is_empty()) else {
            continue;
        };
        if login.username.is_empty() || !seen.insert((site, login.username.to_lowercase())) {
            continue;
        }
        let name = format!("username:{site}");
        names.add(
            &name,
            &login.username,
            PlaceholderKind::Username,
            Some(site),
        );
    }
    names.found
}
