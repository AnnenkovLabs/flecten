//! Names close to a path that does not exist.

use std::path::Path;

use fl_base::fs::read_dir_sorted;
use fl_base::strings::locale_compare;
use fl_tool_util::display_path;

/// Edits between two names, or 3 for anything above 2.
fn distance(a: &[char], b: &[char]) -> usize {
    if a.len().abs_diff(b.len()) > 2 {
        return 3;
    }
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0; b.len() + 1];
    for (i, left) in a.iter().enumerate() {
        current[0] = i + 1;
        for (j, right) in b.iter().enumerate() {
            current[j + 1] = (previous[j + 1] + 1)
                .min(current[j] + 1)
                .min(previous[j] + usize::from(left != right));
        }
        previous.copy_from_slice(&current);
    }
    previous[b.len()]
}

fn stem(name: &str) -> &str {
    match name.rfind('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    }
}

pub(super) fn missing_path(cwd: &Path, path: &Path) -> Vec<String> {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return Vec::new();
    };
    let want = name.to_string_lossy().to_lowercase();
    let want_chars: Vec<char> = want.chars().collect();
    let Ok(entries) = read_dir_sorted(folder) else {
        return Vec::new();
    };
    let mut scored: Vec<(u8, String)> = entries
        .into_iter()
        .filter_map(|entry| {
            let lower = entry.name.to_lowercase();
            let rank = if lower == want {
                0
            } else if stem(&lower) == stem(&want) && stem(&want).chars().count() >= 2 {
                1
            } else if want_chars.len() >= 3 && (lower.contains(&want) || want.contains(&lower)) {
                2
            } else if distance(&lower.chars().collect::<Vec<_>>(), &want_chars) <= 2 {
                3
            } else {
                return None;
            };
            Some((rank, display_path(cwd, &entry.path)))
        })
        .collect();
    scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| locale_compare(&a.1, &b.1)));
    scored.into_iter().take(3).map(|(_, path)| path).collect()
}
