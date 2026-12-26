//! A terminal screen without a window.

mod grid;

use std::collections::VecDeque;

use fl_base::strings::is_space;

use grid::{Cursor, Row, blank_rows, fit};

#[derive(Clone, Copy)]
enum State {
    Text,
    Escape,
    Sequence,
    /// A title, a clipboard, a query and the like: text for the terminal itself, by its length.
    Command(usize),
    CommandEscape(usize),
    Charset,
}

/// Replays the output of a terminal. Redrawn lines, spinners and progress bars end in their last
/// state, lines that leave the top go to a limited scrollback, and programs on the alternate
/// screen leave nothing behind.
pub struct Vt100Screen {
    cols: usize,
    rows: usize,
    grid: VecDeque<Row>,
    cursor: Cursor,
    saved: Cursor,
    state: State,
    params: String,
    max_scrollback: usize,
    scrollback: VecDeque<Row>,
    /// The main screen while the alternate one is shown.
    main: Option<(VecDeque<Row>, Cursor)>,
}

impl Vt100Screen {
    /// `scrollback` is the number of lines kept above the screen.
    pub fn new(cols: u16, rows: u16, scrollback: usize) -> Self {
        let (cols, rows) = (usize::from(cols.max(1)), usize::from(rows.max(1)));
        Self {
            cols,
            rows,
            grid: blank_rows(rows, cols),
            cursor: Cursor::default(),
            saved: Cursor::default(),
            state: State::Text,
            params: String::new(),
            max_scrollback: scrollback,
            scrollback: VecDeque::new(),
            main: None,
        }
    }

    /// Lines above the cursor that no longer fit go to the scrollback.
    pub fn resize(&mut self, cols: u16, rows: u16) {
        (self.cols, self.rows) = (usize::from(cols.max(1)), usize::from(rows.max(1)));
        let (grid, cursor) = match &mut self.main {
            Some((grid, cursor)) => {
                fit(&mut self.grid, &mut self.cursor, self.cols, self.rows);
                (grid, cursor)
            }
            None => (&mut self.grid, &mut self.cursor),
        };
        let above = (cursor.row + 1).saturating_sub(self.rows);
        self.scrollback.extend(grid.drain(..above));
        let excess = self.scrollback.len().saturating_sub(self.max_scrollback);
        self.scrollback.drain(..excess);
        cursor.row -= above;
        fit(grid, cursor, self.cols, self.rows);
        self.saved = self.saved.within(self.cols, self.rows);
    }

    /// Takes output; a sequence may be split between two calls.
    pub fn write(&mut self, output: &str) {
        const MAX_COMMAND: usize = 4096;
        for char in output.chars() {
            self.state = match (self.state, char) {
                (State::Text, _) => self.text(char),
                (State::Escape | State::Sequence, '\x1b') => State::Escape,
                (State::Escape, _) => self.escape(char),
                (State::Sequence, _) => self.sequence(char),
                (State::Command(_), '\x07') | (State::CommandEscape(_), '\\') => State::Text,
                (State::Command(length), '\x1b') => State::CommandEscape(length),
                (State::Command(length) | State::CommandEscape(length), _) => {
                    if length < MAX_COMMAND {
                        State::Command(length + 1)
                    } else {
                        State::Text
                    }
                }
                (State::Charset, _) => State::Text,
            };
        }
    }

    /// The scrollback and the screen, with wrapped rows joined into their lines again.
    pub fn render(&self) -> String {
        let mut lines = Vec::new();
        let mut line = Vec::new();
        for row in self.scrollback.iter().chain(&self.grid) {
            line.extend_from_slice(&row.cells);
            if !row.wrapped {
                lines.push(text_of(&line));
                line.clear();
            }
        }
        if !line.is_empty() {
            lines.push(text_of(&line));
        }
        let end = lines
            .iter()
            .rposition(|line| !line.is_empty())
            .map_or(0, |last| last + 1);
        lines[..end].join("\n")
    }

    fn text(&mut self, char: char) -> State {
        match char {
            '\x1b' => return State::Escape,
            '\r' => self.cursor.col = 0,
            // Output comes with and without the carriage return that a terminal adds, and a line
            // break starts a new line either way.
            '\n' | '\x0b' | '\x0c' => {
                self.cursor.col = 0;
                self.line_feed();
            }
            '\x08' => self.cursor.col = self.cursor.col.saturating_sub(1),
            '\t' => self.cursor.col = ((self.cursor.col / 8 + 1) * 8).min(self.cols - 1),
            '\0'..' ' | '\x7f' => {}
            _ => {
                let mut units = [0; 2];
                for &unit in &*char.encode_utf16(&mut units) {
                    self.put(unit);
                }
            }
        }
        State::Text
    }

    fn put(&mut self, unit: u16) {
        if self.cursor.col >= self.cols {
            self.grid[self.cursor.row].wrapped = true;
            self.cursor.col = 0;
            self.line_feed();
        }
        self.grid[self.cursor.row].cells[self.cursor.col] = unit;
        self.cursor.col += 1;
    }

    fn escape(&mut self, char: char) -> State {
        match char {
            '[' => {
                self.params.clear();
                return State::Sequence;
            }
            ']' | 'P' | 'X' | '^' | '_' => return State::Command(0),
            ' '..='/' => return State::Charset,
            '7' => self.saved = self.cursor,
            '8' => self.cursor = self.saved,
            'D' => self.line_feed(),
            'E' => {
                self.cursor.col = 0;
                self.line_feed();
            }
            'M' if self.cursor.row > 0 => self.cursor.row -= 1,
            'M' => self.scroll_down(1),
            'c' => self.clear(),
            _ => {}
        }
        State::Text
    }

    fn sequence(&mut self, char: char) -> State {
        const MAX_PARAMS: usize = 64;
        if matches!(char, '@'..='~') {
            let params = std::mem::take(&mut self.params);
            self.dispatch(char, &params);
            return State::Text;
        }
        if self.params.len() < MAX_PARAMS {
            self.params.push(char);
        }
        State::Sequence
    }

    fn dispatch(&mut self, last: char, params: &str) {
        if let Some(modes) = params.strip_prefix('?') {
            let alternate = modes
                .split(';')
                .any(|mode| ["1049", "1047", "47"].contains(&mode));
            match last {
                'h' if alternate => self.enter_alternate(),
                'l' if alternate => self.leave_alternate(),
                _ => {}
            }
            return;
        }
        // With another prefix or a mark before its last letter a sequence means something else.
        if params.contains(|char| !matches!(char, '0'..='9' | ';' | ':')) {
            return;
        }
        let mut numbers = params.split(';').map(|part| {
            let digits = part.split(':').next().unwrap_or_default();
            digits
                .parse::<usize>()
                .unwrap_or(0)
                .min(usize::from(u16::MAX))
        });
        let mode = numbers.next().unwrap_or(0);
        let count = mode.max(1);
        let second = numbers.next().unwrap_or(0).max(1);
        let (last_row, last_col) = (self.rows - 1, self.cols - 1);
        let Cursor { row, col } = self.cursor;
        match last {
            'A' => self.cursor.row = row.saturating_sub(count),
            'B' => self.cursor.row = (row + count).min(last_row),
            'C' => self.cursor.col = (col + count).min(last_col),
            'D' => self.cursor.col = col.saturating_sub(count).min(last_col),
            'E' => self.move_to((row + count).min(last_row), 0),
            'F' => self.move_to(row.saturating_sub(count), 0),
            'G' => self.cursor.col = (count - 1).min(last_col),
            'd' => self.cursor.row = (count - 1).min(last_row),
            'H' | 'f' => self.move_to((count - 1).min(last_row), (second - 1).min(last_col)),
            'K' => self.erase_line(mode),
            'J' => self.erase_display(mode),
            'X' => self.fill(col, col + count),
            'P' => self.delete_cells(count),
            '@' => self.insert_cells(count),
            'L' => self.insert_rows(count),
            'M' => self.delete_rows(count),
            'S' => self.scroll_up(count.min(self.rows)),
            'T' => self.scroll_down(count.min(self.rows)),
            's' => self.saved = self.cursor,
            'u' => self.cursor = self.saved,
            _ => {}
        }
    }
}

fn text_of(cells: &[u16]) -> String {
    let text = String::from_utf16_lossy(cells);
    text.trim_end_matches(is_space).to_owned()
}
