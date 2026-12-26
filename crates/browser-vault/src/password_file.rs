//! The password file that browsers and password managers export.

use fl_base::strings::trim;
use fl_base::{Error, Result};

use crate::csv::parse_csv;
use crate::items::ImportedPassword;
use crate::sites::host_of_url;

/// The entries of the file and how many could not be read. The header row says which column is
/// which; the names are those of browsers, 1Password, Bitwarden and Apple Passwords.
pub(crate) fn read_password_file(text: &str) -> Result<(Vec<ImportedPassword>, usize)> {
    let mut rows = parse_csv(text).into_iter();
    let header: Vec<String> = rows
        .next()
        .unwrap_or_default()
        .iter()
        .map(|name| trim(name).to_lowercase())
        .collect();
    let column = |names: &[&str]| {
        header
            .iter()
            .position(|name| names.contains(&name.as_str()))
    };
    let (Some(url), Some(username), Some(password)) = (
        column(&["url", "login_uri", "website"]),
        column(&["username", "login_username"]),
        column(&["password", "login_password"]),
    ) else {
        return Err(Error::invalid(
            "This is not a password export: it needs url, username and password columns.",
        ));
    };
    let title = column(&["title", "name"]);
    let notes = column(&["notes", "note"]);
    let code = column(&["otpauth", "login_totp", "totp"]);
    let mut passwords = Vec::new();
    let mut unreadable = 0;
    for row in rows {
        let field = |at: Option<usize>| at.and_then(|at| row.get(at)).cloned().unwrap_or_default();
        let address = field(Some(url));
        // Bitwarden puts several addresses of one login into one field.
        let address = trim(address.split(',').next().unwrap_or_default());
        let site = if address.contains("://") {
            host_of_url(address)
        } else {
            host_of_url(&format!("https://{address}"))
        };
        let password = field(Some(password));
        match site {
            Some(site) if !password.is_empty() => passwords.push(ImportedPassword {
                site,
                username: field(Some(username)),
                password,
                title: field(title),
                notes: field(notes),
                code: field(code),
            }),
            _ => unreadable += 1,
        }
    }
    Ok((passwords, unreadable))
}
