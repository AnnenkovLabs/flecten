//! Blocks as `path:line: text` for matches and `path-line- text` for context.

use super::block::Block;

pub(super) struct Rendered {
    pub lines: Vec<String>,
    /// Matches shown.
    pub count: usize,
    pub truncated: bool,
}

pub(super) fn render(blocks: &[Block], has_context: bool, limit: usize, offset: usize) -> Rendered {
    let mut lines: Vec<String> = Vec::new();
    let (mut seen, mut count, mut truncated) = (0, 0, false);
    let grouped = has_context || blocks.iter().any(|block| block.lines.len() > 1);
    for block in blocks {
        if seen + block.matches <= offset {
            seen += block.matches;
            continue;
        }
        if count >= limit {
            truncated = true;
            break;
        }
        if grouped && !lines.is_empty() {
            lines.push("--".into());
        }
        let mut shown = 0;
        for line in &block.lines {
            if line.matched {
                if seen < offset {
                    seen += 1;
                    continue;
                }
                if count >= limit {
                    truncated = true;
                    break;
                }
                seen += 1;
                count += 1;
                shown += 1;
            } else if seen < offset {
                continue;
            }
            let mark = if line.matched { ':' } else { '-' };
            lines.push(format!(
                "{}{mark}{}{mark} {}",
                block.path, line.number, line.text
            ));
        }
        if truncated && shown == 0 && lines.last().is_some_and(|line| line == "--") {
            lines.pop();
        }
    }
    Rendered {
        lines,
        count,
        truncated,
    }
}
