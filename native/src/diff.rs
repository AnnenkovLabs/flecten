use napi::bindgen_prelude::*;
use napi_derive::napi;
use rustc_hash::FxHashMap;

const MAX_CELLS: usize = 4_000_000;
const CONTEXT: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
enum OpKind {
    Ctx,
    Add,
    Del,
}

struct Op<'a> {
    kind: OpKind,
    old_line: Option<u32>,
    new_line: Option<u32>,
    text: &'a str,
}

#[napi(object)]
pub struct DiffLineOut {
    pub kind: String,
    pub old_line: Either<u32, Null>,
    pub new_line: Either<u32, Null>,
    pub text: String,
}

#[napi(object)]
pub struct DiffHunkOut {
    pub header: String,
    pub lines: Vec<DiffLineOut>,
}

#[napi(object)]
pub struct DiffResultOut {
    pub add: u32,
    pub del: u32,
    pub hunks: Vec<DiffHunkOut>,
}

fn split_lines(text: &str) -> Vec<&str> {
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

fn build_ops<'a>(old_lines: &[&'a str], new_lines: &[&'a str]) -> Option<Vec<Op<'a>>> {
    let rows = old_lines.len();
    let cols = new_lines.len();
    if rows == 0 {
        return Some(
            new_lines
                .iter()
                .enumerate()
                .map(|(i, &text)| Op {
                    kind: OpKind::Add,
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
                    kind: OpKind::Del,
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
    for idx in 0..pre {
        let line_no = (idx + 1) as u32;
        ops.push(Op {
            kind: OpKind::Ctx,
            old_line: Some(line_no),
            new_line: Some(line_no),
            text: old_lines[idx],
        });
    }

    if rem_rows == 0 {
        for col in pre..cols {
            ops.push(Op {
                kind: OpKind::Add,
                old_line: None,
                new_line: Some((col + 1) as u32),
                text: new_lines[col],
            });
        }
        return Some(ops);
    }
    if rem_cols == 0 {
        for row in pre..rows {
            ops.push(Op {
                kind: OpKind::Del,
                old_line: Some((row + 1) as u32),
                new_line: None,
                text: old_lines[row],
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
                if down >= right { down } else { right }
            };
            table[row_off + col] = val;
        }
    }

    let mut row = 0usize;
    let mut col = 0usize;
    while row < rem_rows && col < rem_cols {
        if old_ids[row] == new_ids[col] {
            ops.push(Op {
                kind: OpKind::Ctx,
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
                kind: OpKind::Del,
                old_line: Some((pre + row + 1) as u32),
                new_line: None,
                text: old_lines[pre + row],
            });
            row += 1;
        } else {
            ops.push(Op {
                kind: OpKind::Add,
                old_line: None,
                new_line: Some((pre + col + 1) as u32),
                text: new_lines[pre + col],
            });
            col += 1;
        }
    }
    while row < rem_rows {
        ops.push(Op {
            kind: OpKind::Del,
            old_line: Some((pre + row + 1) as u32),
            new_line: None,
            text: old_lines[pre + row],
        });
        row += 1;
    }
    while col < rem_cols {
        ops.push(Op {
            kind: OpKind::Add,
            old_line: None,
            new_line: Some((pre + col + 1) as u32),
            text: new_lines[pre + col],
        });
        col += 1;
    }
    Some(ops)
}

fn hunk_header(lines: &[Op<'_>]) -> String {
    let first = lines.first();
    let old_start = first.and_then(|l| l.old_line).unwrap_or(1);
    let new_start = first.and_then(|l| l.new_line).unwrap_or(1);
    let old_count = lines.iter().filter(|l| l.old_line.is_some()).count();
    let new_count = lines.iter().filter(|l| l.new_line.is_some()).count();
    let oc = if old_count == 0 { 1 } else { old_count };
    let nc = if new_count == 0 { 1 } else { new_count };
    format!("@@ -{},{} +{},{} @@", old_start, oc, new_start, nc)
}

fn group_hunks(ops: &[Op<'_>]) -> Vec<DiffHunkOut> {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (index, op) in ops.iter().enumerate() {
        if op.kind == OpKind::Ctx {
            continue;
        }
        let start = index.saturating_sub(CONTEXT);
        let end = (index + CONTEXT + 1).min(ops.len());
        if let Some(prev) = ranges.last_mut() {
            if start <= prev.1 {
                prev.1 = end;
                continue;
            }
        }
        ranges.push((start, end));
    }

    ranges
        .into_iter()
        .map(|(start, end)| {
            let slice = &ops[start..end];
            let header = hunk_header(slice);
            let lines = slice
                .iter()
                .map(|op| DiffLineOut {
                    kind: match op.kind {
                        OpKind::Ctx => "ctx".to_owned(),
                        OpKind::Add => "add".to_owned(),
                        OpKind::Del => "del".to_owned(),
                    },
                    old_line: match op.old_line {
                        Some(v) => Either::A(v),
                        None => Either::B(Null),
                    },
                    new_line: match op.new_line {
                        Some(v) => Either::A(v),
                        None => Either::B(Null),
                    },
                    text: op.text.to_owned(),
                })
                .collect();
            DiffHunkOut { header, lines }
        })
        .collect()
}

#[napi(js_name = "diffText")]
pub fn diff_text(old_text: String, new_text: String) -> Result<DiffResultOut> {
    if old_text == new_text {
        return Ok(DiffResultOut {
            add: 0,
            del: 0,
            hunks: Vec::new(),
        });
    }
    let old_lines = split_lines(&old_text);
    let new_lines = split_lines(&new_text);

    let Some(ops) = build_ops(&old_lines, &new_lines) else {
        return Ok(DiffResultOut {
            add: new_lines.len() as u32,
            del: old_lines.len() as u32,
            hunks: Vec::new(),
        });
    };

    let mut add = 0u32;
    let mut del = 0u32;
    for op in &ops {
        match op.kind {
            OpKind::Add => add += 1,
            OpKind::Del => del += 1,
            OpKind::Ctx => {}
        }
    }

    Ok(DiffResultOut {
        add,
        del,
        hunks: group_hunks(&ops),
    })
}
