type ParserState = "normal" | "esc" | "csi" | "osc" | "osc_esc" | "charset";

interface Row {
  cells: string[];
  /** The text continues on the next row because it hit the right margin. */
  wrapped: boolean;
}

interface ScrollLine {
  readonly text: string;
  readonly wrapped: boolean;
}

const ALT_SCREEN_MODES = new Set(["1049", "1047", "47"]);
const MAX_CSI_PARAMS = 64;
const MAX_OSC_LENGTH = 4096;

function clamp(value: number, min: number, max: number): number {
  return value < min ? min : value > max ? max : value;
}

function blankRow(cols: number): Row {
  return { cells: new Array<string>(cols).fill(" "), wrapped: false };
}

/**
 * Headless VT100 screen for PTY output. Carriage-return overwrites, cursor moves and erase
 * sequences collapse spinners and progress bars into their final state; lines that scroll off
 * the top go to a bounded scrollback, and full-screen apps on the alternate screen leave no
 * history behind.
 */
export class Vt100Screen {
  #cols: number;
  #rows: number;
  #grid: Row[];
  #row = 0;
  #col = 0;
  #state: ParserState = "normal";
  #params = "";
  #oscLength = 0;
  readonly #maxScrollback: number;
  #scrollback: ScrollLine[] = [];
  #main: { grid: Row[]; row: number; col: number } | undefined;
  #saved = { row: 0, col: 0 };

  constructor(cols = 80, rows = 24, scrollback = 2_000) {
    this.#cols = Math.max(1, Math.floor(cols));
    this.#rows = Math.max(1, Math.floor(rows));
    this.#maxScrollback = Math.max(0, Math.floor(scrollback));
    this.#grid = Array.from({ length: this.#rows }, () => blankRow(this.#cols));
  }

  resize(cols: number, rows: number): void {
    const nextCols = Math.max(1, Math.floor(cols));
    const nextRows = Math.max(1, Math.floor(rows));
    this.#grid = Array.from({ length: nextRows }, (_, index) => {
      const row = blankRow(nextCols);
      const old = this.#grid[index];
      if (old) {
        for (let col = 0; col < Math.min(old.cells.length, nextCols); col += 1) {
          row.cells[col] = old.cells[col] ?? " ";
        }
        row.wrapped = old.wrapped;
      }
      return row;
    });
    this.#cols = nextCols;
    this.#rows = nextRows;
    this.#row = clamp(this.#row, 0, nextRows - 1);
    this.#col = clamp(this.#col, 0, nextCols - 1);
  }

  write(chunk: string): void {
    for (let index = 0; index < chunk.length; index += 1) {
      const ch = chunk[index] ?? "";
      const code = chunk.charCodeAt(index);
      if (this.#state === "normal") this.#normal(ch, code);
      else if (this.#state === "esc") this.#escape(ch);
      else if (this.#state === "csi") this.#csi(ch, code);
      else if (this.#state === "osc") {
        if (code === 0x07) {
          this.#state = "normal";
          this.#oscLength = 0;
        } else if (code === 0x1b) {
          this.#state = "osc_esc";
        } else {
          this.#oscLength += 1;
          if (this.#oscLength >= MAX_OSC_LENGTH) {
            this.#state = "normal";
            this.#oscLength = 0;
          }
        }
      } else if (this.#state === "osc_esc") {
        if (ch === "\\") {
          this.#state = "normal";
          this.#oscLength = 0;
        } else {
          this.#oscLength += 2;
          if (this.#oscLength >= MAX_OSC_LENGTH) {
            this.#state = "normal";
            this.#oscLength = 0;
          } else {
            this.#state = "osc";
          }
        }
      } else this.#state = "normal";
    }
  }

  /** Scrollback plus the visible screen, with wrapped rows joined back into their lines. */
  render(): string {
    const lines: string[] = [];
    let pending = "";
    const push = (text: string, wrapped: boolean): void => {
      pending += wrapped ? text : text.trimEnd();
      if (!wrapped) {
        lines.push(pending);
        pending = "";
      }
    };
    for (const line of this.#scrollback) push(line.text, line.wrapped);
    for (const row of this.#grid) push(row.cells.join(""), row.wrapped);
    if (pending.length > 0) lines.push(pending.trimEnd());
    while (lines.length > 0 && lines.at(-1) === "") lines.pop();
    return lines.join("\n");
  }

  #normal(ch: string, code: number): void {
    if (code === 0x1b) this.#state = "esc";
    else if (ch === "\r") this.#col = 0;
    else if (ch === "\n" || code === 0x0b || code === 0x0c) {
      // Output reaches this screen with and without the tty's CR insertion; a newline always
      // starts a fresh line so logs render the same either way.
      this.#col = 0;
      this.#lineFeed();
    } else if (ch === "\b") this.#col = Math.max(0, this.#col - 1);
    else if (ch === "\t") this.#col = Math.min(this.#cols - 1, (Math.floor(this.#col / 8) + 1) * 8);
    else if (code >= 0x20 && code !== 0x7f) {
      if (this.#col >= this.#cols) {
        const row = this.#grid[this.#row];
        if (row) row.wrapped = true;
        this.#col = 0;
        this.#lineFeed();
      }
      const row = this.#grid[this.#row];
      if (row) row.cells[this.#col] = ch;
      this.#col += 1;
    }
  }

  #escape(ch: string): void {
    this.#state = "normal";
    if (ch === "[") {
      this.#state = "csi";
      this.#params = "";
    } else if (ch === "]") {
      this.#state = "osc";
      this.#oscLength = 0;
    } else if (ch === "(" || ch === ")") this.#state = "charset";
    else if (ch === "7") this.#saved = { row: this.#row, col: this.#col };
    else if (ch === "8") {
      this.#row = clamp(this.#saved.row, 0, this.#rows - 1);
      this.#col = clamp(this.#saved.col, 0, this.#cols - 1);
    } else if (ch === "D") this.#lineFeed();
    else if (ch === "E") {
      this.#col = 0;
      this.#lineFeed();
    } else if (ch === "M") {
      if (this.#row > 0) this.#row -= 1;
      else this.#scrollDown(1);
    } else if (ch === "c") this.#clearScreen();
  }

  #csi(ch: string, code: number): void {
    if (code >= 0x40 && code <= 0x7e) {
      this.#dispatch(ch, this.#params);
      this.#state = "normal";
    } else if (this.#params.length < MAX_CSI_PARAMS) {
      this.#params += ch;
    }
  }

  #dispatch(final: string, raw: string): void {
    const privateMode = raw.startsWith("?");
    const clean = privateMode || raw.startsWith(">") ? raw.slice(1) : raw;
    if (privateMode) {
      if (
        (final === "h" || final === "l") &&
        clean.split(";").some((mode) => ALT_SCREEN_MODES.has(mode))
      ) {
        this.#alternate(final === "h");
      }
      return;
    }
    const nums =
      clean.length === 0 ? [] : clean.split(";").map((part) => Number.parseInt(part, 10) || 0);
    const p0 = nums[0] ?? 0;
    const n = p0 || 1;
    const lastRow = this.#rows - 1;
    const lastCol = this.#cols - 1;
    if (final === "A") this.#row = clamp(this.#row - n, 0, lastRow);
    else if (final === "B") this.#row = clamp(this.#row + n, 0, lastRow);
    else if (final === "C") this.#col = clamp(this.#col + n, 0, lastCol);
    else if (final === "D") this.#col = clamp(this.#col - n, 0, lastCol);
    else if (final === "E" || final === "F") {
      this.#row = clamp(this.#row + (final === "E" ? n : -n), 0, lastRow);
      this.#col = 0;
    } else if (final === "G") this.#col = clamp(n - 1, 0, lastCol);
    else if (final === "d") this.#row = clamp(n - 1, 0, lastRow);
    else if (final === "H" || final === "f") {
      this.#row = clamp(n - 1, 0, lastRow);
      this.#col = clamp(((nums[1] ?? 0) || 1) - 1, 0, lastCol);
    } else if (final === "K") this.#eraseLine(p0);
    else if (final === "J") this.#eraseDisplay(p0);
    else if (final === "X") this.#fill(this.#col, Math.min(this.#cols, this.#col + n));
    else if (final === "P" || final === "@") this.#shiftCells(final === "P" ? -n : n);
    else if (final === "L" || final === "M") this.#shiftRows(final === "L" ? n : -n);
    else if (final === "S") this.#scrollUp(n);
    else if (final === "T") this.#scrollDown(n);
    else if (final === "s") this.#saved = { row: this.#row, col: this.#col };
    else if (final === "u") {
      this.#row = clamp(this.#saved.row, 0, lastRow);
      this.#col = clamp(this.#saved.col, 0, lastCol);
    }
  }

  #fill(from: number, to: number): void {
    const row = this.#grid[this.#row];
    if (!row) return;
    for (let col = Math.max(0, from); col < to; col += 1) row.cells[col] = " ";
    row.wrapped = false;
  }

  #eraseLine(mode: number): void {
    if (mode === 0) this.#fill(this.#col, this.#cols);
    else if (mode === 1) this.#fill(0, Math.min(this.#cols, this.#col + 1));
    else this.#fill(0, this.#cols);
  }

  #eraseDisplay(mode: number): void {
    if (mode === 2 || mode === 3) {
      this.#grid = this.#grid.map(() => blankRow(this.#cols));
      if (mode === 3) this.#scrollback = [];
      return;
    }
    const row = this.#row;
    this.#eraseLine(mode === 1 ? 1 : 0);
    for (let index = 0; index < this.#rows; index += 1) {
      if (mode === 1 ? index < row : index > row) this.#grid[index] = blankRow(this.#cols);
    }
  }

  #shiftCells(count: number): void {
    const row = this.#grid[this.#row];
    if (!row) return;
    const cells = row.cells;
    if (count < 0) cells.splice(this.#col, -count);
    else cells.splice(this.#col, 0, ...new Array<string>(count).fill(" "));
    row.cells = [
      ...cells,
      ...new Array<string>(Math.max(0, this.#cols - cells.length)).fill(" "),
    ].slice(0, this.#cols);
  }

  #shiftRows(count: number): void {
    const rows = this.#grid;
    if (count > 0)
      rows.splice(this.#row, 0, ...Array.from({ length: count }, () => blankRow(this.#cols)));
    else rows.splice(this.#row, -count);
    while (rows.length < this.#rows) rows.push(blankRow(this.#cols));
    this.#grid = rows.slice(0, this.#rows);
  }

  #lineFeed(): void {
    if (this.#row + 1 < this.#rows) this.#row += 1;
    else this.#scrollUp(1);
  }

  #scrollUp(count: number): void {
    for (let index = 0; index < count; index += 1) {
      const top = this.#grid.shift();
      if (top && !this.#main && this.#maxScrollback > 0) {
        const text = top.cells.join("");
        this.#scrollback.push({ text: top.wrapped ? text : text.trimEnd(), wrapped: top.wrapped });
        if (this.#scrollback.length > this.#maxScrollback) this.#scrollback.shift();
      }
      this.#grid.push(blankRow(this.#cols));
    }
  }

  #scrollDown(count: number): void {
    for (let index = 0; index < count; index += 1) {
      this.#grid.pop();
      this.#grid.unshift(blankRow(this.#cols));
    }
  }

  #alternate(enter: boolean): void {
    if (enter && !this.#main) {
      this.#main = { grid: this.#grid, row: this.#row, col: this.#col };
      this.#clearScreen();
    } else if (!enter && this.#main) {
      this.#grid = this.#main.grid;
      this.#row = this.#main.row;
      this.#col = this.#main.col;
      this.#main = undefined;
    }
  }

  #clearScreen(): void {
    this.#grid = Array.from({ length: this.#rows }, () => blankRow(this.#cols));
    this.#row = 0;
    this.#col = 0;
  }
}
