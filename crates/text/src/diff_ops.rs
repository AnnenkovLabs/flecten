//! Line matching by longest common subsequence.

use rustc_hash::FxHashMap;

use crate::diff::DiffLineKind;

// shortcut: the table is capped at 4M cells and larger pairs get counts without hunks; a linear
// space algorithm would lift the cap.
const MAX_CELLS: usize = 4_000_000;

pub(super) struct Op<'a> {
    pub(super) kind: DiffLineKind,
    pub(super) old_line: Option<u32>,
    pub(super) new_line: Option<u32>,
    pub(super) text: &'a str,
}

pub(super) fn split_lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let mut lines = Vec::with_capacity(bytes.len() / 32 + 1);
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            let end = if i > start && bytes[i - 1] == b'\r' {
                i - 1
            } else {
                i
            };
            lines.push(&text[start..end]);
            start = i + 1;
        }
        i += 1;
    }
    if start < bytes.len() {
        lines.push(&text[start..]);
    }
    lines
}

pub(super) fn build_ops<'a>(old_lines: &[&'a str], new_lines: &[&'a str]) -> Option<Vec<Op<'a>>> {
    let rows = old_lines.len();
    let cols = new_lines.len();
    if rows == 0 {
        return Some(
            new_lines
                .iter()
                .enumerate()
                .map(|(i, &text)| Op {
                    kind: DiffLineKind::Add,
                    old_line: None,
                    new_line: Some((i + 1) as u32),
                    text,
                })
                .collect(),
        );
    }
    if cols == 0 {
        return Some(
            old_lines
                .iter()
                .enumerate()
                .map(|(i, &text)| Op {
                    kind: DiffLineKind::Del,
                    old_line: Some((i + 1) as u32),
                    new_line: None,
                    text,
                })
                .collect(),
        );
    }
    if rows.saturating_mul(cols) > MAX_CELLS {
        return None;
    }

    let mut pre = 0usize;
    let min_len = rows.min(cols);
    while pre < min_len && old_lines[pre] == new_lines[pre] {
        pre += 1;
    }

    let rem_rows = rows - pre;
    let rem_cols = cols - pre;

    let mut ops = Vec::with_capacity(rows + cols);
    for (idx, &text) in old_lines.iter().enumerate().take(pre) {
        let line_no = (idx + 1) as u32;
        ops.push(Op {
            kind: DiffLineKind::Ctx,
            old_line: Some(line_no),
            new_line: Some(line_no),
            text,
        });
    }

    if rem_rows == 0 {
        for (col, &text) in new_lines.iter().enumerate().skip(pre) {
            ops.push(Op {
                kind: DiffLineKind::Add,
                old_line: None,
                new_line: Some((col + 1) as u32),
                text,
            });
        }
        return Some(ops);
    }
    if rem_cols == 0 {
        for (row, &text) in old_lines.iter().enumerate().skip(pre) {
            ops.push(Op {
                kind: DiffLineKind::Del,
                old_line: Some((row + 1) as u32),
                new_line: None,
                text,
            });
        }
        return Some(ops);
    }

    let mut intern: FxHashMap<&'a str, u32> =
        FxHashMap::with_capacity_and_hasher(rem_rows + rem_cols, Default::default());
    let mut next_id = 0u32;
    let mut old_ids = Vec::with_capacity(rem_rows);
    for &line in &old_lines[pre..] {
        let id = *intern.entry(line).or_insert_with(|| {
            let cur = next_id;
            next_id += 1;
            cur
        });
        old_ids.push(id);
    }
    let mut new_ids = Vec::with_capacity(rem_cols);
    for &line in &new_lines[pre..] {
        let id = *intern.entry(line).or_insert_with(|| {
            let cur = next_id;
            next_id += 1;
            cur
        });
        new_ids.push(id);
    }

    let width = rem_cols + 1;
    let mut table = vec![0i32; (rem_rows + 1) * width];

    for row in (0..rem_rows).rev() {
        let oi = old_ids[row];
        let row_off = row * width;
        let next_row_off = row_off + width;
        for col in (0..rem_cols).rev() {
            let val = if oi == new_ids[col] {
                table[next_row_off + col + 1] + 1
            } else {
                let down = table[next_row_off + col];
                let right = table[row_off + col + 1];
                down.max(right)
            };
            table[row_off + col] = val;
        }
    }

    let mut row = 0usize;
    let mut col = 0usize;
    while row < rem_rows && col < rem_cols {
        if old_ids[row] == new_ids[col] {
            ops.push(Op {
                kind: DiffLineKind::Ctx,
                old_line: Some((pre + row + 1) as u32),
                new_line: Some((pre + col + 1) as u32),
                text: old_lines[pre + row],
            });
            row += 1;
            col += 1;
            continue;
        }
        let down = table[(row + 1) * width + col];
        let right = table[row * width + col + 1];
        if down >= right {
            ops.push(Op {
                kind: DiffLineKind::Del,
                old_line: Some((pre + row + 1) as u32),
                new_line: None,
                text: old_lines[pre + row],
            });
            row += 1;
        } else {
            ops.push(Op {
                kind: DiffLineKind::Add,
                old_line: None,
                new_line: Some((pre + col + 1) as u32),
                text: new_lines[pre + col],
            });
            col += 1;
        }
    }
    while row < rem_rows {
        ops.push(Op {
            kind: DiffLineKind::Del,
            old_line: Some((pre + row + 1) as u32),
            new_line: None,
            text: old_lines[pre + row],
        });
        row += 1;
    }
    while col < rem_cols {
        ops.push(Op {
            kind: DiffLineKind::Add,
            old_line: None,
            new_line: Some((pre + col + 1) as u32),
            text: new_lines[pre + col],
        });
        col += 1;
    }
    Some(ops)
}
