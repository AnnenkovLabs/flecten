//! What differs between two versions of a plan, for the model and for the review.

use fl_text::{DiffLineKind, diff_text};

/// Unified diff, so the agent reads exactly what the user changed.
pub(super) fn plan_diff(before: &str, after: &str) -> String {
    let mut lines = vec!["```diff".to_owned()];
    lines.extend(diff_text(before, after).unified_lines());
    lines.push("```".to_owned());
    lines.join("\n")
}

/// Lines of `after` that are new, and the line that follows each removal.
pub(super) fn changed_lines(before: &str, after: &str) -> Vec<u64> {
    let mut changed: Vec<u64> = Vec::new();
    for hunk in diff_text(before, after).hunks {
        let mut last = hunk
            .lines
            .iter()
            .find_map(|line| line.new_line)
            .unwrap_or(1);
        for (index, line) in hunk.lines.iter().enumerate() {
            if let Some(new_line) = line.new_line {
                last = new_line;
            }
            let marked = match line.kind {
                DiffLineKind::Add => last,
                DiffLineKind::Del if index == 0 => last,
                DiffLineKind::Del => last + 1,
                DiffLineKind::Ctx => continue,
            };
            if !changed.contains(&u64::from(marked)) {
                changed.push(u64::from(marked));
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_added_lines_and_the_line_after_a_removal() {
        assert_eq!(changed_lines("a\nb\nc", "a\nx\nb\nc"), [2]);
        assert_eq!(changed_lines("a\nb\nc", "a\nc"), [2]);
        assert!(plan_diff("a", "b").contains("\n-a\n+b\n"));
    }
}
