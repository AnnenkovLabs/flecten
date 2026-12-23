// Pure text operations on a Markdown table. Offsets are relative to `from` in the document. No DOM.
export interface Cell {
  from: number;
  to: number;
  /** The cell as written, trimmed, with `\|` read back as `|`. */
  text: string;
}
export interface Row {
  from: number;
  to: number;
  cells: Cell[];
}
export interface Table {
  from: number;
  to: number;
  /** The header first; the delimiter line is kept apart. */
  rows: Row[];
  delimiter: Row | undefined;
}
export interface Change {
  from: number;
  to: number;
  insert: string;
}

export const unescapeCell = (text: string) => text.split("\\|").join("|");
export const escapeCell = (text: string) => text.split("|").join("\\|");

function parseRow(text: string, from: number): Row {
  const pipes: number[] = [];
  for (let i = 0; i < text.length; i++) {
    if (text[i] === "\\") i++;
    else if (text[i] === "|") pipes.push(i);
  }
  const edges = [-1, ...pipes, text.length];
  const cells: Cell[] = [];
  for (let i = 0; i + 1 < edges.length; i++) {
    const start = (edges[i] as number) + 1;
    const end = edges[i + 1] as number;
    const raw = text.slice(start, end);
    // Text before the first pipe and after the last one is not a cell when it is blank.
    if ((i === 0 || i + 2 === edges.length) && pipes.length && !raw.trim()) continue;
    cells.push({ from: from + start, to: from + end, text: unescapeCell(raw.trim()) });
  }
  return { from, to: from + text.length, cells };
}

export function parseTable(source: string, from = 0): Table {
  let at = from;
  const lines = source.split("\n").map((line) => {
    const row = parseRow(line, at);
    at += line.length + 1;
    return row;
  });
  const [header, delimiter, ...body] = lines as [Row, Row | undefined, ...Row[]];
  return { from, to: from + source.length, rows: [header, ...body], delimiter };
}

const columns = (table: Table) => table.rows[0]?.cells.length ?? 0;

/** Rewrites only the range of one cell. */
export function setCell(table: Table, row: number, column: number, value: string) {
  const line = table.rows[row];
  if (!line) return;
  const written = escapeCell(value.split("\n").join(" ").trim());
  const cell = line.cells[column];
  if (cell) {
    if (unescapeCell(written) === cell.text) return;
    return { from: cell.from, to: cell.to, insert: ` ${written} ` };
  }
  // A short row: add the missing cells at its end.
  const last = line.cells.at(-1);
  const closed = last && line.to > last.to;
  const missing = "   |".repeat(column - line.cells.length);
  return { from: line.to, to: line.to, insert: `${closed ? "" : " |"}${missing} ${written} |` };
}

export function addRow(table: Table): Change {
  return { from: table.to, to: table.to, insert: `\n|${"   |".repeat(columns(table))}` };
}

export function removeRow(table: Table, row: number): Change | undefined {
  const line = table.rows[row];
  if (!row || !line) return;
  return { from: line.from - 1, to: line.to, insert: "" };
}

function rewrite(table: Table, change: (cells: string[], fill: string) => void): Change {
  const lines = [table.rows[0], table.delimiter, ...table.rows.slice(1)];
  const insert = lines
    .filter((row) => row !== undefined)
    .map((row) => {
      const cells = row.cells.map((c) => escapeCell(c.text));
      while (cells.length < columns(table)) cells.push("");
      change(cells, row === table.delimiter ? "---" : "");
      return `| ${cells.join(" | ")} |`;
    })
    .join("\n");
  return { from: table.from, to: table.to, insert };
}

export const addColumn = (table: Table) => rewrite(table, (cells, fill) => cells.push(fill));

/** Removing the only column removes the table. */
export function removeColumn(table: Table, column: number): Change {
  if (columns(table) < 2) return { from: table.from, to: table.to, insert: "" };
  return rewrite(table, (cells) => cells.splice(column, 1));
}
