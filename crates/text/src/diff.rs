//! Line diff grouped into hunks with three lines of context.

use serde::{Deserialize, Serialize};

use crate::diff_ops::{Op, build_ops, split_lines};

const CONTEXT: usize = 3;

/// Whether a line is unchanged, inserted or removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiffLineKind {
    Ctx,
    Add,
    Del,
}

impl DiffLineKind {
    /// The unified diff prefix.
    pub fn mark(self) -> char {
        match self {
            Self::Ctx => ' ',
            Self::Add => '+',
            Self::Del => '-',
        }
    }
}

/// One line of a hunk with its one-based line numbers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
    pub text: String,
}

/// A run of changes and its `@@` header.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffHunk {
    pub header: String,
    pub lines: Vec<DiffLine>,
}

/// Added and removed line counts, with hunks unless the pair was too large to align.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffResult {
    pub add: u32,
    pub del: u32,
    pub hunks: Vec<DiffHunk>,
}

impl DiffResult {
    /// Every hunk header followed by its marked lines.
    pub fn unified_lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        for hunk in &self.hunks {
            out.push(hunk.header.clone());
            let marked = hunk.lines.iter();
            out.extend(marked.map(|line| format!("{}{}", line.kind.mark(), line.text)));
        }
        out
    }
}

fn hunk_header(lines: &[Op<'_>]) -> String {
    let first = lines.first();
    let old_start = first.and_then(|l| l.old_line).unwrap_or(1);
    let new_start = first.and_then(|l| l.new_line).unwrap_or(1);
    let old_count = lines.iter().filter(|l| l.old_line.is_some()).count();
    let new_count = lines.iter().filter(|l| l.new_line.is_some()).count();
    format!(
        "@@ -{old_start},{} +{new_start},{} @@",
        old_count.max(1),
        new_count.max(1)
    )
}

fn group_hunks(ops: &[Op<'_>]) -> Vec<DiffHunk> {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (index, op) in ops.iter().enumerate() {
        if op.kind == DiffLineKind::Ctx {
            continue;
        }
        let start = index.saturating_sub(CONTEXT);
        let end = (index + CONTEXT + 1).min(ops.len());
        match ranges.last_mut() {
            Some(previous) if start <= previous.1 => previous.1 = end,
            _ => ranges.push((start, end)),
        }
    }
    let line = |op: &Op<'_>| DiffLine {
        kind: op.kind,
        old_line: op.old_line,
        new_line: op.new_line,
        text: op.text.to_owned(),
    };
    ranges
        .into_iter()
        .map(|(start, end)| DiffHunk {
            header: hunk_header(&ops[start..end]),
            lines: ops[start..end].iter().map(line).collect(),
        })
        .collect()
}

/// Compares two texts line by line; CRLF and LF endings are equal.
pub fn diff_text(old_text: &str, new_text: &str) -> DiffResult {
    if old_text == new_text {
        return DiffResult::default();
    }
    let old_lines = split_lines(old_text);
    let new_lines = split_lines(new_text);
    let Some(ops) = build_ops(&old_lines, &new_lines) else {
        return DiffResult {
            add: new_lines.len() as u32,
            del: old_lines.len() as u32,
            hunks: Vec::new(),
        };
    };
    let count = |kind| ops.iter().filter(|op| op.kind == kind).count() as u32;
    DiffResult {
        add: count(DiffLineKind::Add),
        del: count(DiffLineKind::Del),
        hunks: group_hunks(&ops),
    }
}
