//! The Markdown being written: the document, and the link or table cell that is still open.

use fl_base::strings::trim;

use crate::html::{collapse_inline, is_space};

#[derive(Default)]
pub(super) struct Writer {
    out: String,
    link: Option<(String, String)>,
    cell: Option<String>,
    row: Vec<String>,
    in_pre: bool,
    in_code: bool,
    /// The source had white space after the last thing written.
    space: bool,
}

impl Writer {
    /// Where inline content goes now.
    fn target(&mut self) -> &mut String {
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

    /// The start or end of a block. Inside a link or a cell it only separates words.
    pub(super) fn block(&mut self, mark: &str) {
        if self.inline() {
            self.space = true;
        } else {
            self.out.push_str(mark);
            self.space = false;
        }
    }

    pub(super) fn pre(&mut self, open: bool) {
        if open {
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

    pub(super) fn cell(&mut self) {
        self.end_cell();
        self.cell = Some(String::new());
        self.space = false;
    }

    pub(super) fn end_cell(&mut self) {
        if self.cell.is_some() {
            self.end_link();
        }
        if let Some(cell) = self.cell.take() {
            self.row.push(collapse_inline(&cell).replace('|', "\\|"));
            self.space = false;
        }
    }

    pub(super) fn row(&mut self) {
        self.end_row();
    }

    pub(super) fn end_row(&mut self) {
        self.end_cell();
        if !self.row.is_empty() {
            self.out
                .push_str(&format!("\n| {} |", self.row.join(" | ")));
            self.row.clear();
        }
    }

    pub(super) fn finish(mut self) -> String {
        self.end_link();
        self.end_row();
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
            out.push(trim(line).to_owned());
        }
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    out.join("\n")
}
