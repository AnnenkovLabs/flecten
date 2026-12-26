//! Cells of the screen and how they change.

use std::collections::VecDeque;

use super::Vt100Screen;

const BLANK: u16 = b' ' as u16;

/// Cells hold UTF-16 units, so a character of two units is two cells wide, as emoji are.
#[derive(Clone)]
pub(super) struct Row {
    pub cells: Vec<u16>,
    /// The text goes on in the next row because it reached the right margin.
    pub wrapped: bool,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Cursor {
    pub row: usize,
    pub col: usize,
}

impl Vt100Screen {
    pub(super) fn move_to(&mut self, row: usize, col: usize) {
        self.cursor = Cursor { row, col };
    }

    pub(super) fn fill(&mut self, from: usize, to: usize) {
        let to = to.min(self.cols);
        let row = &mut self.grid[self.cursor.row];
        row.cells[from.min(to)..to].fill(BLANK);
        row.wrapped = false;
    }

    pub(super) fn erase_line(&mut self, mode: usize) {
        match mode {
            0 => self.fill(self.cursor.col, self.cols),
            1 => self.fill(0, self.cursor.col + 1),
            _ => self.fill(0, self.cols),
        }
    }

    pub(super) fn erase_display(&mut self, mode: usize) {
        let row = self.cursor.row;
        let rows = match mode {
            1 => 0..row,
            2 | 3 => 0..self.rows,
            _ => row + 1..self.rows,
        };
        if mode < 2 {
            self.erase_line(mode);
        }
        for row in rows {
            self.grid[row] = Row::blank(self.cols);
        }
        if mode == 3 {
            self.scrollback.clear();
        }
    }

    pub(super) fn delete_cells(&mut self, count: usize) {
        let (from, cols) = (self.cursor.col.min(self.cols), self.cols);
        let cells = &mut self.grid[self.cursor.row].cells;
        cells.drain(from..(from + count).min(cols));
        cells.resize(cols, BLANK);
    }

    pub(super) fn insert_cells(&mut self, count: usize) {
        let (from, cols) = (self.cursor.col.min(self.cols), self.cols);
        let cells = &mut self.grid[self.cursor.row].cells;
        cells.splice(from..from, vec![BLANK; count.min(cols - from)]);
        cells.truncate(cols);
    }

    pub(super) fn insert_rows(&mut self, count: usize) {
        for _ in 0..count.min(self.rows - self.cursor.row) {
            self.grid.insert(self.cursor.row, Row::blank(self.cols));
            self.grid.pop_back();
        }
    }

    pub(super) fn delete_rows(&mut self, count: usize) {
        for _ in 0..count.min(self.rows - self.cursor.row) {
            self.grid.remove(self.cursor.row);
            self.grid.push_back(Row::blank(self.cols));
        }
    }

    pub(super) fn line_feed(&mut self) {
        if self.cursor.row + 1 < self.rows {
            self.cursor.row += 1;
        } else {
            self.scroll_up(1);
        }
    }

    pub(super) fn scroll_up(&mut self, count: usize) {
        for _ in 0..count {
            let top = self.grid.pop_front();
            self.grid.push_back(Row::blank(self.cols));
            if let Some(top) = top.filter(|_| self.main.is_none()) {
                self.scrollback.push_back(top);
                if self.scrollback.len() > self.max_scrollback {
                    self.scrollback.pop_front();
                }
            }
        }
    }

    pub(super) fn scroll_down(&mut self, count: usize) {
        for _ in 0..count {
            self.grid.pop_back();
            self.grid.push_front(Row::blank(self.cols));
        }
    }

    pub(super) fn enter_alternate(&mut self) {
        if self.main.is_none() {
            let grid = std::mem::take(&mut self.grid);
            self.main = Some((grid, self.cursor));
            self.clear();
        }
    }

    pub(super) fn leave_alternate(&mut self) {
        if let Some((grid, cursor)) = self.main.take() {
            self.grid = grid;
            self.cursor = cursor;
        }
    }

    pub(super) fn clear(&mut self) {
        self.grid = blank_rows(self.rows, self.cols);
        self.cursor = Cursor::default();
    }
}

impl Cursor {
    pub fn within(self, cols: usize, rows: usize) -> Self {
        Self {
            row: self.row.min(rows - 1),
            col: self.col.min(cols - 1),
        }
    }
}

impl Row {
    pub fn blank(cols: usize) -> Self {
        Self {
            cells: vec![BLANK; cols],
            wrapped: false,
        }
    }
}

pub(super) fn blank_rows(rows: usize, cols: usize) -> VecDeque<Row> {
    (0..rows).map(|_| Row::blank(cols)).collect()
}

pub(super) fn fit(grid: &mut VecDeque<Row>, cursor: &mut Cursor, cols: usize, rows: usize) {
    grid.resize_with(rows, || Row::blank(cols));
    for row in grid.iter_mut() {
        row.cells.resize(cols, BLANK);
    }
    *cursor = cursor.within(cols, rows);
}
