//! The Markdown being written: the document, and the link, table cell, list or quote still open.

use fl_base::strings::trim;

use crate::html::{collapse_inline, is_space};

#[derive(Default)]
pub(super) struct Writer {
    out: String,
    link: Option<(String, String)>,
    cell: Option<String>,
    row: Vec<String>,
    /// The columns and rows the open cell covers.
    span: (usize, usize),
    /// For each column, in how many of the next rows a cell above still covers it.
    covered: Vec<usize>,
    /// The open lists, with the next number of a numbered one.
    lists: Vec<Option<u32>>,
    /// Nothing is written after the marker of a list item yet.
    fresh_item: bool,
    /// What was written before each open quote.
    quoted: Vec<String>,
    in_pre: bool,
    in_code: bool,
    /// The source had white space after the last thing written.
    space: bool,
}

impl Writer {
    /// Where inline content goes now.
    fn target(&mut self) -> &mut String {
        self.fresh_item = false;
        match (&mut self.link, &mut self.cell) {
            (Some((_, label)), _) => label,
            (None, Some(cell)) => cell,
            (None, None) => &mut self.out,
        }
    }

    fn inline(&mut self) -> bool {
        self.link.is_some() || self.cell.is_some()
    }

    pub(super) fn text(&mut self, decoded: &str) {
        if self.in_pre {
            self.target().push_str(decoded);
            return;
        }
        let compact = collapse_inline(decoded);
        let spaced = self.space || decoded.starts_with(is_space);
        if compact.is_empty() {
            self.space = spaced;
            return;
        }
        // Words of the document are kept apart even where the source has no space between
        // elements; a label or a cell, and what follows inline code, keep the spacing of the source.
        let inline = self.inline();
        let in_code = self.in_code;
        let target = self.target();
        let apart = match target.chars().last() {
            None | Some('\n' | ' ') => false,
            Some('`') => !in_code && spaced,
            Some(_) => spaced || !inline,
        };
        if apart {
            target.push(' ');
        }
        target.push_str(&compact);
        self.space = decoded.ends_with(is_space);
    }

    /// Words that stand for something that is not text, apart from their neighbours.
    pub(super) fn word(&mut self, words: &str) {
        if !words.is_empty() {
            self.space = true;
            self.text(words);
            self.space = true;
        }
    }

    /// The start or end of a block. Inside a link or a cell it only separates words.
    pub(super) fn block(&mut self, mark: &str) {
        if self.inline() {
            self.space = true;
        } else if !self.fresh_item {
            self.out.push_str(mark);
            self.space = false;
        }
    }

    /// Ends the line, unless nothing is on it.
    fn line_break(&mut self) {
        if !self.inline() && !self.fresh_item && !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
    }

    pub(super) fn list(&mut self, number: Option<u32>) {
        if self.lists.is_empty() {
            self.block("\n\n");
        }
        self.lists.push(number);
        // A list at the start of an item begins on the next line.
        self.fresh_item = false;
    }

    pub(super) fn end_list(&mut self) {
        self.lists.pop();
        if self.lists.is_empty() {
            self.block("\n\n");
        } else {
            self.line_break();
        }
    }

    pub(super) fn item(&mut self) {
        if self.inline() {
            self.space = true;
            return;
        }
        let outer = self.lists.len().saturating_sub(1);
        // A nested item starts where the text of its parent does.
        let indent: usize = self.lists[..outer]
            .iter()
            .map(|list| if list.is_some() { 3 } else { 2 })
            .sum();
        let marker = match self.lists.last_mut() {
            Some(Some(number)) => {
                let marker = format!("{number}. ");
                *number = number.saturating_add(1);
                marker
            }
            _ => "- ".to_owned(),
        };
        self.fresh_item = false;
        self.line_break();
        self.block(&format!("{}{marker}", " ".repeat(indent)));
        self.fresh_item = true;
    }

    pub(super) fn quote(&mut self) {
        if self.inline() {
            self.space = true;
            return;
        }
        self.quoted.push(std::mem::take(&mut self.out));
        self.fresh_item = false;
        self.space = false;
    }

    /// Writes the quote with its mark before every line.
    pub(super) fn end_quote(&mut self) {
        if self.inline() {
            self.space = true;
            return;
        }
        let Some(before) = self.quoted.pop() else {
            return;
        };
        let quote = clean(&std::mem::replace(&mut self.out, before));
        if quote.is_empty() {
            return;
        }
        self.out.push_str("\n\n");
        for line in quote.split('\n') {
            let mark = if line.is_empty() { ">" } else { "> " };
            self.out.push_str(&format!("{mark}{line}\n"));
        }
        self.out.push('\n');
        self.space = false;
    }

    /// A table with a code block only lays the page out: its cells are written as blocks.
    fn unfold_row(&mut self) {
        self.end_link();
        let cell = self.cell.take();
        for part in self.row.drain(..).chain(cell) {
            self.out.push_str("\n\n");
            self.out.push_str(&collapse_inline(&part));
        }
    }

    pub(super) fn pre(&mut self, open: bool) {
        if open {
            if self.cell.is_some() {
                self.unfold_row();
            }
            self.fresh_item = false;
            self.in_pre = true;
            self.out.push_str("\n\n```\n");
        } else if self.in_pre {
            self.in_pre = false;
            self.out.push_str("\n```\n\n");
        }
    }

    pub(super) fn code(&mut self, open: bool) {
        if self.in_pre || open == self.in_code {
            return;
        }
        self.in_code = open;
        let space = open && self.space;
        let target = self.target();
        if space && !target.is_empty() && !target.ends_with(['\n', ' ']) {
            target.push(' ');
        }
        target.push('`');
        self.space = false;
    }

    pub(super) fn link(&mut self, href: String) {
        self.end_link();
        self.link = Some((href, String::new()));
    }

    pub(super) fn end_link(&mut self) {
        let Some((href, label)) = self.link.take() else {
            return;
        };
        let label = collapse_inline(&label);
        let link = if label.is_empty() {
            href
        } else {
            format!("[{label}]({href})")
        };
        let target = self.target();
        if !target.is_empty() && !target.ends_with(['\n', ' ']) {
            target.push(' ');
        }
        target.push_str(&link);
        self.space = false;
    }

    /// Empty cells for the columns a cell of a row above covers.
    fn skip_covered(&mut self) {
        while let Some(rows) = self.covered.get_mut(self.row.len())
            && *rows > 0
        {
            *rows -= 1;
            self.row.push(String::new());
        }
    }

    pub(super) fn cell(&mut self, columns: Option<usize>, rows: Option<usize>) {
        self.end_cell();
        self.skip_covered();
        // Bounds, so that a number of the page cannot make the table huge.
        let columns = columns.unwrap_or(1).clamp(1, 100);
        self.span = (columns, rows.unwrap_or(1).clamp(1, 1000));
        self.cell = Some(String::new());
        self.space = false;
    }

    pub(super) fn end_cell(&mut self) {
        if self.cell.is_some() {
            self.end_link();
        }
        if let Some(cell) = self.cell.take() {
            let (columns, rows) = self.span;
            let from = self.row.len();
            self.row.push(collapse_inline(&cell).replace('|', "\\|"));
            self.row.resize(from + columns, String::new());
            self.covered
                .resize(self.covered.len().max(from + columns), 0);
            self.covered[from..from + columns].fill(rows - 1);
            self.space = false;
        }
    }

    pub(super) fn row(&mut self) {
        self.end_row();
    }

    pub(super) fn end_row(&mut self) {
        self.end_cell();
        if self.row.is_empty() {
            return;
        }
        // The columns after the last cell that cells above still cover.
        while self
            .covered
            .iter()
            .skip(self.row.len())
            .any(|&rows| rows > 0)
        {
            self.skip_covered();
            if self.covered.get(self.row.len()).is_some() {
                self.row.push(String::new());
            }
        }
        self.out
            .push_str(&format!("\n| {} |", self.row.join(" | ")));
        self.row.clear();
        self.fresh_item = false;
    }

    pub(super) fn end_table(&mut self) {
        self.end_row();
        self.covered.clear();
    }

    pub(super) fn finish(mut self) -> String {
        self.end_link();
        self.end_row();
        while !self.quoted.is_empty() {
            self.end_quote();
        }
        clean(&self.out)
    }
}

/// Trims lines outside code blocks and keeps at most one empty line between them.
fn clean(raw: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut in_code = false;
    let mut blank = false;
    for line in raw.split('\n') {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            blank = false;
            out.push(line.trim_end().to_owned());
        } else if in_code {
            out.push(line.replace('\r', ""));
        } else if trim(line).is_empty() {
            if !blank && !out.is_empty() {
                out.push(String::new());
            }
            blank = true;
        } else {
            blank = false;
            // Only the writer indents: it does so for nested list items.
            let indent = line.len() - line.trim_start_matches(' ').len();
            out.push(format!("{}{}", &line[..indent], trim(line)));
        }
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    out.join("\n")
}
