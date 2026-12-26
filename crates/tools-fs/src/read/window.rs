//! The requested lines of a file too large to hold, kept within a byte budget.

use std::collections::VecDeque;
use std::path::Path;

use fl_base::{Abort, Result, utf16};
use fl_tool_util::Encoding;

use super::decode::decode_chunks;

pub(super) struct Line {
    pub text: String,
    /// Units of the whole line, set when `text` holds only its start.
    pub clipped_from: Option<usize>,
}

pub(super) struct Window {
    pub lines: Vec<Line>,
    /// Number of the first line in `lines`.
    pub first: usize,
    /// Lines seen.
    pub total: usize,
    /// Whether the file was read to its end.
    pub complete: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Range {
    /// `limit` lines from this one.
    From(usize),
    /// The last so many lines, at most `limit` of them from their start.
    Tail(usize),
}

#[derive(Default)]
struct Current {
    text: String,
    units: usize,
    full_units: usize,
    carriage: bool,
    content: bool,
}

struct Collector {
    range: Range,
    limit: usize,
    budget: usize,
    left: usize,
    kept: VecDeque<Line>,
    line: Current,
    total: usize,
}

impl Collector {
    fn wanted(&self) -> bool {
        match self.range {
            Range::From(offset) => {
                self.total + 1 >= offset && self.total + 1 < offset.saturating_add(self.limit)
            }
            Range::Tail(_) => true,
        }
    }

    fn append(&mut self, piece: &str) {
        if piece.is_empty() {
            return;
        }
        self.line.content = true;
        self.line.carriage = piece.ends_with('\r');
        if !self.wanted() {
            return;
        }
        let units = utf16::len(piece);
        self.line.full_units += units;
        let room = self.left.saturating_sub(self.line.units);
        let taken = utf16::head(piece, room);
        self.line.units += utf16::len(taken);
        self.line.text.push_str(taken);
    }

    fn end_line(&mut self) {
        let wanted = self.wanted();
        self.total += 1;
        let mut line = std::mem::take(&mut self.line);
        if !wanted {
            return;
        }
        let clipped = line.full_units > line.units;
        if line.text.ends_with('\r') {
            line.text.pop();
        }
        if let Range::Tail(count) = self.range {
            if self.kept.len() == count {
                self.kept.pop_front();
            }
        } else {
            self.left = self.left.saturating_sub(line.units);
        }
        self.kept.push_back(Line {
            text: line.text,
            clipped_from: clipped.then(|| line.full_units - usize::from(line.carriage)),
        });
    }
}

pub(super) fn read_window(
    path: &Path,
    encoding: Encoding,
    bom_bytes: usize,
    range: Range,
    limit: usize,
    budget: usize,
    signal: &Abort,
) -> Result<Window> {
    let mut collector = Collector {
        range,
        limit,
        budget,
        left: budget,
        kept: VecDeque::new(),
        line: Current::default(),
        total: 0,
    };
    let complete = decode_chunks(path, encoding, bom_bytes, signal, &mut |text| {
        let mut pieces = text.split('\n');
        if let Some(first) = pieces.next() {
            collector.append(first);
        }
        for piece in pieces {
            collector.end_line();
            if matches!(collector.range, Range::Tail(_)) {
                collector.left = collector.budget;
            }
            collector.append(piece);
        }
        // A line beyond the range is known to exist: enough, unless the end is asked for.
        Ok(match collector.range {
            Range::From(offset) => collector.total < offset.saturating_add(limit),
            Range::Tail(_) => true,
        })
    })?;
    if complete && collector.line.content {
        collector.end_line();
    }
    let total = collector.total;
    let first = match range {
        Range::From(offset) => offset,
        Range::Tail(count) => total.saturating_sub(count) + 1,
    };
    let mut lines = Vec::from(collector.kept);
    lines.truncate(limit);
    Ok(Window {
        lines,
        first,
        total,
        complete,
    })
}
