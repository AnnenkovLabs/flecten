//! Path patterns of an area: a file, a directory, or a glob with `*` and `**`.

/// Normalizes a pattern typed by a person or proposed by a model.
pub fn clean_pattern(pattern: &str) -> String {
    let slashed = fl_base::strings::trim(pattern).replace('\\', "/");
    let mut clean = slashed.as_str();
    while let Some(rest) = clean.strip_prefix("./") {
        clean = rest;
    }
    clean.trim_matches('/').to_owned()
}

/// `*` matches any run of characters inside one path segment.
fn segment_matches(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    let [first, middle @ .., last] = parts.as_slice() else {
        return pattern == name;
    };
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    for part in middle {
        match rest.find(part) {
            Some(found) => rest = &rest[found + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

fn segments_match(pattern: &[&str], path: &[&str]) -> bool {
    match pattern.split_first() {
        // The pattern is used up: it names the path itself or one of its directories.
        None => true,
        Some((&"**", rest)) => {
            rest.is_empty() || (0..=path.len()).any(|skip| segments_match(rest, &path[skip..]))
        }
        Some((part, rest)) => path
            .split_first()
            .is_some_and(|(name, path)| segment_matches(part, name) && segments_match(rest, path)),
    }
}

/// Files that a pattern names, holds in a folder or covers as a glob, in the order of `files`.
pub fn select_paths(patterns: &[String], files: &[String]) -> Vec<String> {
    let clean: Vec<String> = patterns
        .iter()
        .map(|p| clean_pattern(p))
        .filter(|p| !p.is_empty())
        .collect();
    let split: Vec<Vec<&str>> = clean.iter().map(|p| p.split('/').collect()).collect();
    let covered = |file: &&String| {
        let segments: Vec<&str> = file.split('/').collect();
        split
            .iter()
            .any(|pattern| segments_match(pattern, &segments))
    };
    files.iter().filter(covered).cloned().collect()
}
