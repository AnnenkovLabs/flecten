//! The header of a rule file that limits it to some paths.

use fl_base::strings;

/// A rule file split into its path globs and its text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedRuleFile {
    pub paths: Vec<String>,
    pub body: String,
}

fn unquoted(value: &str) -> &str {
    ['"', '\'']
        .iter()
        .find_map(|&quote| value.strip_prefix(quote)?.strip_suffix(quote))
        .map_or(value, strings::trim)
}

/// Reads the optional frontmatter with its `paths:` list.
pub fn parse_rule_frontmatter(text: &str) -> ParsedRuleFile {
    let text = text.replace("\r\n", "\n");
    let parts = text
        .starts_with("---\n")
        .then(|| text[4..].find("\n---").map(|at| at + 4))
        .flatten();
    let Some(close) = parts else {
        return ParsedRuleFile {
            paths: Vec::new(),
            body: strings::trim(&text).to_owned(),
        };
    };
    let after = text[close + 4..].find('\n').map(|at| close + 4 + at + 1);
    let body = after.map_or("", |at| strings::trim(&text[at..])).to_owned();

    let mut paths = Vec::new();
    let mut keep = |value: &str| {
        let clean = unquoted(strings::trim(value));
        if !clean.is_empty() {
            paths.push(clean.to_owned());
        }
    };
    let mut in_paths = false;
    for line in text[4..close].split('\n') {
        let trimmed = strings::trim(line);
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(inline) = trimmed.strip_prefix("paths:") {
            let inline = strings::trim(inline);
            in_paths = inline.is_empty();
            match inline
                .strip_prefix('[')
                .and_then(|list| list.strip_suffix(']'))
            {
                Some(list) => list.split(',').for_each(&mut keep),
                None => keep(inline),
            }
        } else if in_paths {
            if let Some(item) = trimmed.strip_prefix("- ") {
                keep(item);
            } else if !line.starts_with([' ', '\t']) {
                in_paths = false;
            }
        }
    }
    ParsedRuleFile { paths, body }
}
